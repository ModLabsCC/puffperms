//! Small copies of the services that puffperms talks to, for tests.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;

use crate::app::{App, Host, Level, Player, Sender};
use crate::commands;
use crate::core::context::ContextSet;
use crate::core::text::Text;
use crate::net::Socket;
use crate::puffcube::Puffcube;
use crate::web::crypto::{BrowserKey, Key, open};

pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    let end = loop {
        if let Some(end) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
        let length = stream.read(&mut buffer).await.ok().filter(|&n| n > 0)?;
        data.extend_from_slice(&buffer[..length]);
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next()?.split(' ').map(str::to_owned);
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .map_or(0, |(_, value)| value.parse().unwrap_or(0));
    let mut body = data[end + 4..].to_vec();
    while body.len() < length {
        let length = stream.read(&mut buffer).await.ok().filter(|&n| n > 0)?;
        body.extend_from_slice(&buffer[..length]);
    }
    Some(Request {
        method: first.next()?,
        path: first.next()?,
        headers,
        body,
    })
}

/// Answers every request with a status, more headers and a body. Gives the address
pub async fn serve(
    answer: impl Fn(Request) -> (u16, Vec<(&'static str, String)>, Vec<u8>) + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let answer = Rc::new(answer);
    tokio::task::spawn_local(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let answer = answer.clone();
            tokio::task::spawn_local(async move {
                if let Some(request) = read_request(&mut stream).await {
                    let (status, headers, body) = answer(request);
                    let mut head =
                        format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\n", body.len());
                    for (name, value) in headers {
                        head += &format!("{name}: {value}\r\n");
                    }
                    let _ = stream.write_all(format!("{head}\r\n").as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                    let _ = stream.shutdown().await;
                }
            });
        }
    });
    address
}

/// The data of a network, with versions, and its messages
pub async fn fake_puffcube() -> Puffcube {
    let data: RefCell<BTreeMap<String, BTreeMap<String, (Value, i64)>>> = RefCell::default();
    let messages: RefCell<Vec<Value>> = RefCell::default();
    let address = serve(move |request| {
        let (path, after) = request
            .path
            .split_once("?after=")
            .unwrap_or((&request.path, ""));
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let mut data = data.borrow_mut();
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let (status, answer) = match (request.method.as_str(), &parts[..]) {
            ("GET", ["network"]) => (
                200,
                json!({ "me": { "name": "bedwars-1", "group": "bedwars" }, "groups": [] }),
            ),
            ("GET", ["network", "data", owner, key]) => {
                let entry = data.get(*owner).and_then(|keys| keys.get(*key)).cloned();
                let (value, version) = entry.unwrap_or((Value::Null, 0));
                (200, json!({ "value": value, "version": version }))
            }
            ("PUT", ["network", "data", owner, key]) => {
                let keys = data.entry((*owner).to_owned()).or_default();
                let entry = keys.entry((*key).to_owned()).or_insert((Value::Null, 0));
                if body["version"] == entry.1 {
                    *entry = (body["value"].clone(), entry.1 + 1);
                    (200, json!({ "version": entry.1 }))
                } else {
                    (409, json!({ "error": "newer" }))
                }
            }
            ("DELETE", ["network", "data", owner]) => {
                data.remove(*owner);
                (200, json!({}))
            }
            ("POST", ["network", "messages"]) => {
                let mut messages = messages.borrow_mut();
                let id = messages.len() + 1;
                messages.push(json!({ "id": id, "topic": body["topic"], "body": body["body"] }));
                (200, json!({}))
            }
            ("GET", ["network", "messages"]) => {
                let messages = messages.borrow();
                let after = after.parse().unwrap_or(messages.len());
                (
                    200,
                    json!({ "messages": messages[after..], "last": messages.len() }),
                )
            }
            _ => (404, json!({ "error": "not_found" })),
        };
        (status, Vec::new(), answer.to_string().into_bytes())
    })
    .await;
    Puffcube { address }
}

type Lines = tokio::sync::broadcast::Sender<(usize, String)>;

/// What the website of LuckPerms has: a place for data, and channels between a server and a browser
#[derive(Default)]
pub struct Website {
    pub address: String,
    pub contents: RefCell<BTreeMap<String, Value>>,
    channels: RefCell<BTreeMap<String, Lines>>,
    members: Cell<usize>,
}

impl Website {
    pub async fn open() -> Rc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let site = Rc::new(Self {
            address: format!("http://{}/", listener.local_addr().unwrap()),
            ..Self::default()
        });
        let this = site.clone();
        tokio::task::spawn_local(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let site = this.clone();
                tokio::task::spawn_local(async move { site.answer(stream).await });
            }
        });
        site
    }

    /// Settings that use this website
    pub fn config(&self) -> String {
        let address = &self.address;
        format!("bytebin-url: {address}\nbytesocks-url: {address}\ncommands-rate-limit: false\n")
    }

    /// Puts something on the website, as a browser does
    pub fn put(&self, data: Value) -> String {
        let code = crate::core::random::code(8);
        self.contents.borrow_mut().insert(code.clone(), data);
        code
    }

    pub fn get(&self, code: &str) -> Value {
        self.contents.borrow()[code].clone()
    }

    async fn answer(&self, mut stream: TcpStream) {
        let mut start = [0; 2048];
        let length = stream.peek(&mut start).await.unwrap_or(0);
        let start = String::from_utf8_lossy(&start[..length]).to_lowercase();
        if start.contains("upgrade: websocket") {
            return self.connect(stream).await;
        }
        let Some(request) = read_request(&mut stream).await else {
            return;
        };
        let named = |name: &str| request.headers.iter().any(|(it, _)| it == name);
        assert!(named("user-agent"), "the website wants to know who asks");
        let (status, location, body) = match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/post") => {
                assert!(named("content-encoding"));
                let code = self.put(crate::web::unpack(&request.body).unwrap());
                (201, code, Vec::new())
            }
            ("GET", "/create") => {
                let code = crate::core::random::code(8);
                let lines = tokio::sync::broadcast::channel(16).0;
                self.channels.borrow_mut().insert(code.clone(), lines);
                (201, code, Vec::new())
            }
            ("GET", path) => match self.contents.borrow().get(&path[1..]) {
                Some(data) => (200, String::new(), crate::web::pack(data).unwrap()),
                None => (404, String::new(), Vec::new()),
            },
            _ => (404, String::new(), Vec::new()),
        };
        let head = format!(
            "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nlocation: {location}\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(&body).await;
        let _ = stream.shutdown().await;
    }

    /// Passes everything on to the others in the channel
    async fn connect(&self, stream: TcpStream) {
        use tokio_tungstenite::tungstenite::handshake::server::Request;
        let mut name = String::new();
        #[expect(clippy::result_large_err, reason = "the library wants it like this")]
        let look = |request: &Request, response| {
            name = request.uri().path()[1..].to_owned();
            Ok(response)
        };
        let socket = tokio_tungstenite::accept_hdr_async(stream, look).await;
        let (mut out, mut incoming) = socket.unwrap().split();
        let lines = self.channels.borrow()[&name].clone();
        let mut others = lines.subscribe();
        let me = self.members.replace(self.members.get() + 1);
        loop {
            tokio::select! {
                line = others.recv() => match line {
                    Ok((from, line)) if from != me => {
                        let _ = out.send(Message::text(line)).await;
                    }
                    Ok(_) => {}
                    Err(_) => break,
                },
                message = incoming.next() => match message {
                    Some(Ok(Message::Text(line))) => {
                        let _ = lines.send((me, line.as_str().to_owned()));
                    }
                    Some(Ok(_)) => {}
                    _ => break,
                },
            }
        }
    }
}

/// A browser with an open web editor
pub struct Browser {
    pub key: Key,
    server: BrowserKey,
    socket: Socket,
}

impl Browser {
    /// Opens the page that a session belongs to
    pub async fn open(site: &Website, session: &Value, key: Key) -> Self {
        let socket = &session["socket"];
        assert_eq!(socket["protocolVersion"], 2);
        let channel = socket["channelId"].as_str().unwrap();
        let url = site.address.replacen("http", "ws", 1) + channel;
        Self {
            key,
            server: BrowserKey::parse(socket["publicKey"].as_str().unwrap()).unwrap(),
            socket: crate::net::open_socket(&url).await.unwrap(),
        }
    }

    pub async fn say(&self, message: Value) {
        self.socket.send(self.key.sign(&message)).await.unwrap();
    }

    pub async fn hello(&self, nonce: &str, session: &str) {
        self.say(json!({
            "type": "hello", "nonce": nonce, "sessionId": session,
            "browser": "Firefox on Linux", "publicKey": self.key.public(),
        }))
        .await;
    }

    /// The next message of the server. Others in the channel are heard, too, but do not count
    pub async fn hear(&self) -> Value {
        let limit = std::time::Duration::from_secs(5);
        loop {
            let frame = tokio::time::timeout(limit, self.socket.receive()).await;
            let frame = frame.expect("the server says nothing").expect("the end");
            if let Some((message, true)) = open(&frame, Some(&self.server)) {
                return message;
            }
        }
    }
}

/// A real database for a test, for example from Docker:
/// `PUFFPERMS_TEST_MYSQL=root:password@127.0.0.1:3306/minecraft`. Without the variable there is no
/// test, except on GitHub, where all of them have to be there
pub fn database(name: &str) -> Option<crate::core::config::Database> {
    let variable = format!("PUFFPERMS_TEST_{}", name.to_uppercase());
    let Ok(value) = std::env::var(&variable) else {
        assert!(std::env::var("CI").is_err(), "{variable} is missing");
        eprintln!("Skipped, because {variable} is not set");
        return None;
    };
    let (login, place) = value.split_once('@').unwrap();
    let (username, password) = login.split_once(':').unwrap();
    let (address, database) = place.split_once('/').unwrap();
    let unique = crate::core::random::code(8);
    Some(crate::core::config::Database {
        address: address.into(),
        database: database.into(),
        username: username.into(),
        password: password.into(),
        table_prefix: format!("t{unique}_"),
        collection_prefix: format!("t{unique}_"),
        connection_uri: String::new(),
    })
}

/// A Minecraft server that only remembers what it is told
#[derive(Default)]
pub struct FakeHost {
    pub players: RefCell<Vec<Player>>,
    pub ops: RefCell<BTreeSet<String>>,
    pub contexts: RefCell<ContextSet>,
    /// What players and the console got to see
    pub said: RefCell<Vec<(String, String)>>,
    pub refreshed: Cell<usize>,
    pub ran: RefCell<Vec<(String, String)>>,
    app: RefCell<Option<Rc<App>>>,
}

impl Host for FakeHost {
    fn players(&self) -> Vec<Player> {
        self.players.borrow().clone()
    }

    fn contexts(&self, _: &str) -> ContextSet {
        self.contexts.borrow().clone()
    }

    fn possible_contexts(&self) -> ContextSet {
        ContextSet::from_iter([("world", "overworld"), ("world", "the_nether")])
    }

    fn is_op(&self, id: &str) -> bool {
        self.ops.borrow().contains(id)
    }

    fn set_op(&self, id: &str, op: bool) {
        if op {
            self.ops.borrow_mut().insert(id.to_owned());
        } else {
            self.ops.borrow_mut().remove(id);
        }
    }

    fn tell(&self, id: &str, text: &Text) {
        let line = (id.to_owned(), text.plain("en"));
        self.said.borrow_mut().push(line);
    }

    fn log(&self, _: Level, line: &str) {
        let line = ("log".to_owned(), line.to_owned());
        self.said.borrow_mut().push(line);
    }

    fn permissions(&self) -> Vec<String> {
        ["minecraft:command.gamemode", "minecraft:command.give"]
            .map(str::to_owned)
            .into()
    }

    fn refresh_commands(&self) {
        self.refreshed.set(self.refreshed.get() + 1);
    }

    fn run_command(&self, id: &str, command: &str) -> LocalBoxFuture<'static, ()> {
        let line = (id.to_owned(), command.to_owned());
        self.ran.borrow_mut().push(line);
        let app = self.app.borrow().clone();
        let id = id.to_owned();
        // The server looks whether the player may use the command
        Box::pin(async move {
            if let Some(app) = app {
                app.answer(&id, "minecraft:command.give");
            }
        })
    }

    fn server_version(&self) -> String {
        "test".to_owned()
    }
}

pub const BOB: &str = "c1d60c50-70b5-4722-8057-87767557e50d";
pub const EVE: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";

/// puffperms on such a server
pub struct Server {
    pub app: Rc<App>,
    pub host: Rc<FakeHost>,
    pub folder: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Server {
    /// Starts with these settings. Bob is online, Eve was here once
    pub async fn start(config: &str) -> Self {
        // Nobody answers there, so this server is not on Puffcube
        let nobody = Puffcube {
            address: "http://127.0.0.1:1".to_owned(),
        };
        Self::start_at(config, nobody).await
    }

    pub async fn start_at(config: &str, puffcube: Puffcube) -> Self {
        let name = format!("puffperms-test-{}", crate::core::random::code(10));
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("config.yml"), config).unwrap();
        let host = Rc::new(FakeHost::default());
        let app = App::start(host.clone(), folder.clone(), puffcube)
            .await
            .unwrap();
        *host.app.borrow_mut() = Some(app.clone());
        let server = Self { app, host, folder };
        server.join(BOB, "Bob").await;
        server.app.login(EVE, "Eve").await.unwrap();
        server
    }

    pub async fn join(&self, id: &str, name: &str) {
        self.app.login(id, name).await.unwrap();
        self.host.players.borrow_mut().push(Player {
            id: id.to_owned(),
            name: name.to_owned(),
            locale: "en_us".to_owned(),
        });
        self.app.joined(id);
    }

    pub fn sender(&self, id: Option<&str>) -> Sender {
        let host = self.host.clone();
        let who = id.unwrap_or("console").to_owned();
        Sender {
            id: id.map(str::to_owned),
            name: id
                .and_then(|id| self.app.online(id))
                .map_or("Console".to_owned(), |player| player.name),
            reply: Rc::new(move |text| host.tell(&who, text)),
        }
    }

    /// Types a command and gives the answer, without colours
    pub async fn run_as(&self, id: Option<&str>, line: &str) -> String {
        self.host.said.borrow_mut().clear();
        let sender = self.sender(id);
        commands::run(&self.app, &sender, "lp", line).await;
        self.said(id.unwrap_or("console"))
    }

    /// The same for the console
    pub async fn run(&self, line: &str) -> String {
        self.run_as(None, line).await
    }

    pub fn said(&self, id: &str) -> String {
        let said = self.host.said.borrow();
        let lines = said.iter().filter(|(who, _)| who == id);
        let lines: Vec<&str> = lines.map(|(_, line)| line.as_str()).collect();
        lines.join("\n")
    }

    pub fn complete(&self, id: Option<&str>, input: &str) -> Vec<String> {
        commands::complete(&self.app, &self.sender(id), input).1
    }

    /// What Puffkin gets to know about a permission
    pub fn check(&self, id: &str, permission: &str) -> Option<bool> {
        self.app.answer(id, permission)
    }
}

/// Waits until something is true
pub async fn until(what: impl Fn() -> bool) {
    for _ in 0..500 {
        if what() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("this never happened");
}
