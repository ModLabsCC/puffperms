//! Small copies of the services that puffperms talks to, for tests.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::puffcube::Puffcube;

pub struct Request {
    pub method: String,
    pub path: String,
    #[expect(dead_code, reason = "the web editor will look at them")]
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
