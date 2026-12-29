//! How servers tell each other that something changed. The messages are the same as the ones of
//! LuckPerms, so a server of another kind with LuckPerms can take part.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{Either, select};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_postgres::AsyncMessage;

use crate::core::action::Action;
use crate::core::config::Broker;
use crate::core::{random, time};
use crate::net::{self, Result, Stream, sleep, text, within};
use crate::puffcube::Puffcube;
use crate::storage::sql::{Dialect, SqlStore, postgres};

const CHANNEL: &str = "luckperms:update";
/// The one of Puffcube cannot have a colon
const TOPIC: &str = "puffperms";
const LIMIT: Duration = Duration::from_secs(10);
/// How often to look if a quiet connection still works
const QUIET: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(5);
/// How long to remember which messages were already here
const REMEMBER: i64 = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// Read everything again
    Update,
    /// Read this user again
    User(String),
    Log(Box<Action>),
    /// Something of another plugin
    Custom {
        channel: String,
        payload: String,
    },
}

impl Message {
    fn encode(&self, id: &str) -> Value {
        match self {
            Self::Update => json!({ "id": id, "type": "update" }),
            Self::User(user) => {
                json!({ "id": id, "type": "userupdate", "content": { "userUuid": user } })
            }
            Self::Log(action) => json!({ "id": id, "type": "log", "content": action.to_json() }),
            Self::Custom { channel, payload } => json!({
                "id": id,
                "type": "custom",
                "content": { "channelId": channel, "payload": payload },
            }),
        }
    }

    fn decode(value: &Value) -> Option<(String, Self)> {
        let id = value["id"].as_str()?.to_owned();
        let content = &value["content"];
        let message = match value["type"].as_str()? {
            "update" => Self::Update,
            "userupdate" => Self::User(random::parse_uuid(content["userUuid"].as_str()?)?),
            "log" => Self::Log(Box::new(Action::from_json(content)?)),
            "custom" => Self::Custom {
                channel: content["channelId"].as_str()?.to_owned(),
                payload: content["payload"].as_str()?.to_owned(),
            },
            _ => return None,
        };
        Some((id, message))
    }
}

/// How the messages travel
pub enum Way {
    Puffcube(Puffcube),
    Sql(Rc<SqlStore>),
    Redis(Broker),
    Nats(Broker),
}

pub struct Messages {
    way: Way,
    /// The messages that were already here, or came from here, and when
    seen: RefCell<HashMap<String, i64>>,
}

/// A connection with what it already received
struct Wire {
    stream: Stream,
    buffer: Vec<u8>,
}

impl Wire {
    async fn send(&mut self, data: &[u8]) -> Result<()> {
        self.stream.write_all(data).await.map_err(text)?;
        self.stream.flush().await.map_err(text)
    }

    /// Waits for the next answer. Nothing gets lost if somebody stops waiting for it
    async fn next<T>(&mut self, parse: impl Fn(&[u8]) -> Result<Option<(T, usize)>>) -> Result<T> {
        loop {
            if let Some((value, used)) = parse(&self.buffer)? {
                self.buffer.drain(..used);
                return Ok(value);
            }
            let mut chunk = [0; 4096];
            let length = self.stream.read(&mut chunk).await.map_err(text)?;
            if length == 0 {
                return Err("the connection was closed".into());
            }
            self.buffer.extend_from_slice(&chunk[..length]);
        }
    }
}

/// The first line, and where the next one starts
fn line(input: &[u8]) -> Option<(&str, usize)> {
    let end = input.windows(2).position(|window| window == b"\r\n")?;
    Some((std::str::from_utf8(&input[..end]).unwrap_or(""), end + 2))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Redis {
    Text(String),
    List(Vec<Redis>),
}

fn parse_redis(input: &[u8]) -> Result<Option<(Redis, usize)>> {
    let Some((first, mut at)) = line(input) else {
        return Ok(None);
    };
    let (kind, rest) = first.split_at_checked(1).unwrap_or_default();
    match kind {
        "+" | ":" => Ok(Some((Redis::Text(rest.to_owned()), at))),
        "-" => Err(format!("Redis says: {rest}")),
        "$" => {
            let Ok(length) = usize::try_from(rest.parse::<i64>().map_err(text)?) else {
                return Ok(Some((Redis::Text(String::new()), at)));
            };
            let Some(data) = input.get(at..at.saturating_add(length)) else {
                return Ok(None);
            };
            if input.len() < at + length + 2 {
                return Ok(None);
            }
            let data = String::from_utf8_lossy(data).into_owned();
            Ok(Some((Redis::Text(data), at + length + 2)))
        }
        "*" => {
            let count: usize = rest.parse().map_err(text)?;
            let mut list = Vec::new();
            for _ in 0..count {
                let Some((value, used)) = parse_redis(&input[at..])? else {
                    return Ok(None);
                };
                list.push(value);
                at += used;
            }
            Ok(Some((Redis::List(list), at)))
        }
        _ => Err("this is no Redis".into()),
    }
}

fn redis_command(parts: &[&str]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", parts.len());
    for part in parts {
        out += &format!("${}\r\n{part}\r\n", part.len());
    }
    out.into_bytes()
}

async fn connect_redis(broker: &Broker) -> Result<Wire> {
    let stream = net::connect(&broker.address, 6379).await?;
    let mut wire = Wire {
        stream,
        buffer: Vec::new(),
    };
    if !broker.password.is_empty() {
        let login = if broker.username.is_empty() {
            redis_command(&["AUTH", &broker.password])
        } else {
            redis_command(&["AUTH", &broker.username, &broker.password])
        };
        wire.send(&login).await?;
        within(LIMIT, "Redis", wire.next(parse_redis)).await?;
    }
    Ok(wire)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Nats {
    Info,
    Ping,
    Pong,
    Message(String),
}

fn parse_nats(input: &[u8]) -> Result<Option<(Nats, usize)>> {
    let Some((first, at)) = line(input) else {
        return Ok(None);
    };
    let mut words = first.split_ascii_whitespace();
    match words.next().unwrap_or("").to_uppercase().as_str() {
        "INFO" | "+OK" => Ok(Some((Nats::Info, at))),
        "PING" => Ok(Some((Nats::Ping, at))),
        "PONG" => Ok(Some((Nats::Pong, at))),
        "MSG" => {
            let length: usize = words
                .next_back()
                .and_then(|length| length.parse().ok())
                .ok_or("NATS sent a strange message")?;
            if input.len() < at.saturating_add(length).saturating_add(2) {
                return Ok(None);
            }
            // Java puts the length in front of it
            let data = input[at..at + length].get(2..).unwrap_or_default();
            let data = String::from_utf8_lossy(data).into_owned();
            Ok(Some((Nats::Message(data), at + length + 2)))
        }
        _ => Err(format!("NATS says: {first}")),
    }
}

async fn connect_nats(broker: &Broker) -> Result<Wire> {
    let stream = net::connect(&broker.address, 4222).await?;
    let mut wire = Wire {
        stream,
        buffer: Vec::new(),
    };
    within(LIMIT, "NATS", async {
        wire.next(parse_nats).await?;
        let mut hello = json!({
            "verbose": false, "pedantic": false, "tls_required": false,
            "name": "puffperms", "lang": "rust", "version": env!("CARGO_PKG_VERSION"),
        });
        for (key, value) in [
            ("user", &broker.username),
            ("pass", &broker.password),
            ("auth_token", &broker.token),
        ] {
            if !value.is_empty() {
                hello[key] = json!(value);
            }
        }
        wire.send(format!("CONNECT {hello}\r\nPING\r\n").as_bytes())
            .await?;
        while wire.next(parse_nats).await? != Nats::Pong {}
        Ok(())
    })
    .await?;
    Ok(wire)
}

/// JSON with nothing but ASCII, because Java writes everything else in a special way
fn ascii_json(value: &Value) -> String {
    let mut out = String::new();
    for c in value.to_string().chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out += &format!("\\u{unit:04x}");
            }
        }
    }
    out
}

impl Messages {
    pub fn new(way: Way) -> Self {
        Self {
            way,
            seen: RefCell::default(),
        }
    }

    pub fn name(&self) -> &'static str {
        match &self.way {
            Way::Puffcube(_) => "Puffcube",
            Way::Sql(store) if store.dialect() == Dialect::Postgres => "PostgreSQL",
            Way::Sql(_) => "Sql",
            Way::Redis(_) => "Redis",
            Way::Nats(_) => "Nats",
        }
    }

    /// Whether this is the first time that somebody sees this message
    fn is_new(&self, id: &str) -> bool {
        let now = time::now();
        let mut seen = self.seen.borrow_mut();
        seen.retain(|_, at| *at > now - REMEMBER);
        seen.insert(id.to_owned(), now).is_none()
    }

    fn table(sql: &str) -> String {
        sql.replace('@', "[messenger]")
    }

    pub async fn send(&self, message: &Message) -> Result<()> {
        let id = random::uuid();
        self.is_new(&id);
        let message = message.encode(&id);
        match &self.way {
            Way::Puffcube(puffcube) => puffcube.send(TOPIC, &message).await,
            Way::Sql(store) => {
                let sql = match store.dialect() {
                    Dialect::Postgres => format!("SELECT 1 FROM pg_notify('{CHANNEL}', ?)"),
                    Dialect::MySql => Self::table("INSERT INTO @ (time, msg) VALUES (NOW(), ?)"),
                };
                let message = message.to_string();
                store
                    .query(&sql, [message.as_str().into()])
                    .await
                    .map(|_| ())
            }
            Way::Redis(broker) => {
                let mut wire = connect_redis(broker).await?;
                let message = message.to_string();
                wire.send(&redis_command(&["PUBLISH", CHANNEL, &message]))
                    .await?;
                within(LIMIT, "Redis", wire.next(parse_redis))
                    .await
                    .map(|_| ())
            }
            Way::Nats(broker) => {
                let message = ascii_json(&message);
                let length = u16::try_from(message.len())
                    .map_err(|_| "this message is too long for NATS")?;
                let mut wire = connect_nats(broker).await?;
                let mut out = format!("PUB {CHANNEL} {}\r\n", message.len() + 2).into_bytes();
                out.extend(length.to_be_bytes());
                out.extend(message.as_bytes());
                out.extend(b"\r\nPING\r\n");
                wire.send(&out).await?;
                within(LIMIT, "NATS", async {
                    while wire.next(parse_nats).await? != Nats::Pong {}
                    Ok(())
                })
                .await
            }
        }
    }

    fn receive(&self, message: &Value, heard: &impl Fn(Message)) {
        if let Some((id, message)) = Message::decode(message)
            && self.is_new(&id)
        {
            heard(message);
        }
    }

    fn receive_text(&self, message: &str, heard: &impl Fn(Message)) {
        if let Ok(message) = serde_json::from_str(message) {
            self.receive(&message, heard);
        }
    }

    /// Listens until somebody drops this. `problem` gets an error once, and nothing when it works
    /// again. After a break, a message can be missing, so `heard` gets an update
    pub async fn listen(&self, heard: impl Fn(Message), problem: impl Fn(Option<String>)) {
        let broken = std::cell::Cell::new(false);
        let ready = || {
            if broken.replace(false) {
                problem(None);
                heard(Message::Update);
            }
        };
        loop {
            let result = match &self.way {
                Way::Puffcube(puffcube) => self.hear_puffcube(puffcube, &heard, &ready).await,
                Way::Sql(store) => match store.dialect() {
                    Dialect::Postgres => self.hear_postgres(store, &heard, &ready).await,
                    Dialect::MySql => self.hear_table(store, &heard, &ready).await,
                },
                Way::Redis(broker) => self.hear_redis(broker, &heard, &ready).await,
                Way::Nats(broker) => self.hear_nats(broker, &heard, &ready).await,
            };
            if let Err(error) = result
                && !broken.replace(true)
            {
                problem(Some(error));
            }
            sleep(RETRY).await;
        }
    }

    async fn hear_puffcube(
        &self,
        puffcube: &Puffcube,
        heard: &impl Fn(Message),
        ready: &impl Fn(),
    ) -> Result<()> {
        let (_, mut last) = puffcube.hear(TOPIC, None).await?;
        ready();
        loop {
            let (messages, next) = puffcube.hear(TOPIC, Some(last)).await?;
            for message in messages {
                self.receive(&message, heard);
            }
            last = next;
        }
    }

    async fn hear_table(
        &self,
        store: &SqlStore,
        heard: &impl Fn(Message),
        ready: &impl Fn(),
    ) -> Result<()> {
        store
            .query(
                &Self::table(
                    "CREATE TABLE IF NOT EXISTS @ (id INT AUTO_INCREMENT NOT NULL, \
                     time TIMESTAMP NOT NULL, msg TEXT NOT NULL, PRIMARY KEY (id), KEY (time)) \
                     DEFAULT CHARSET = utf8mb4",
                ),
                [],
            )
            .await?;
        let latest = Self::table("SELECT MAX(id) FROM @");
        let number = |value: Option<&Option<String>>| -> i64 {
            value
                .and_then(Option::as_deref)
                .and_then(|value| value.parse().ok())
                .unwrap_or(0)
        };
        let rows = store.query(&latest, []).await?;
        let mut last = number(rows.first().and_then(|row| row.first()));
        ready();
        for round in 0_u64.. {
            sleep(Duration::from_secs(1)).await;
            let new = Self::table(
                "SELECT id, msg FROM @ WHERE id > ? AND time > (NOW() - INTERVAL 30 SECOND) \
                 ORDER BY id",
            );
            for row in store.query(&new, [last.into()]).await? {
                last = last.max(number(row.first()));
                if let Some(Some(message)) = row.get(1) {
                    self.receive_text(message, heard);
                }
            }
            if round % 30 == 0 {
                let old = "DELETE FROM @ WHERE time < (NOW() - INTERVAL 60 SECOND)";
                store.query(&Self::table(old), []).await?;
            }
        }
        Ok(())
    }

    async fn hear_postgres(
        &self,
        store: &SqlStore,
        heard: &impl Fn(Message),
        ready: &impl Fn(),
    ) -> Result<()> {
        let (client, mut connection) = postgres(store.database()).await?;
        let messages = async {
            while let Some(message) = poll_fn(|context| connection.poll_message(context)).await {
                if let AsyncMessage::Notification(message) = message.map_err(text)?
                    && message.channel() == CHANNEL
                {
                    self.receive_text(message.payload(), heard);
                }
            }
            Err("the connection was closed".to_owned())
        };
        let questions = async {
            let mut sql = format!("LISTEN \"{CHANNEL}\"");
            loop {
                let ask = async { client.batch_execute(&sql).await.map_err(text) };
                within(LIMIT, "PostgreSQL", ask).await?;
                if sql != "SELECT 1" {
                    ready();
                    "SELECT 1".clone_into(&mut sql);
                }
                sleep(QUIET).await;
            }
        };
        match select(pin!(messages), pin!(questions)).await {
            Either::Left((result, _)) | Either::Right((result, _)) => result,
        }
    }

    async fn hear_redis(
        &self,
        broker: &Broker,
        heard: &impl Fn(Message),
        ready: &impl Fn(),
    ) -> Result<()> {
        let mut wire = connect_redis(broker).await?;
        wire.send(&redis_command(&["SUBSCRIBE", CHANNEL])).await?;
        within(LIMIT, "Redis", wire.next(parse_redis)).await?;
        ready();
        let mut asked = false;
        loop {
            let answer = match select(pin!(wire.next(parse_redis)), pin!(sleep(QUIET))).await {
                Either::Left((answer, _)) => Some(answer?),
                Either::Right(_) => None,
            };
            match answer {
                Some(answer) => {
                    asked = false;
                    if let Redis::List(parts) = answer
                        && let [Redis::Text(kind), _, Redis::Text(message)] = &parts[..]
                        && kind == "message"
                    {
                        self.receive_text(message, heard);
                    }
                }
                None if asked => return Err("Redis does not answer".into()),
                None => {
                    asked = true;
                    wire.send(&redis_command(&["PING"])).await?;
                }
            }
        }
    }

    async fn hear_nats(
        &self,
        broker: &Broker,
        heard: &impl Fn(Message),
        ready: &impl Fn(),
    ) -> Result<()> {
        let mut wire = connect_nats(broker).await?;
        wire.send(format!("SUB {CHANNEL} 1\r\n").as_bytes()).await?;
        ready();
        let mut asked = false;
        loop {
            let answer = match select(pin!(wire.next(parse_nats)), pin!(sleep(QUIET))).await {
                Either::Left((answer, _)) => Some(answer?),
                Either::Right(_) => None,
            };
            match answer {
                Some(answer) => {
                    asked = false;
                    match answer {
                        Nats::Ping => wire.send(b"PONG\r\n").await?,
                        Nats::Message(message) => self.receive_text(&message, heard),
                        Nats::Info | Nats::Pong => {}
                    }
                }
                None if asked => return Err("NATS does not answer".into()),
                None => {
                    asked = true;
                    wire.send(b"PING\r\n").await?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::action::{CONSOLE_ID, CONSOLE_NAME, Target};
    use crate::storage::tests::{BOB, run};
    use crate::testing::{database, fake_puffcube};

    #[test]
    fn answers_can_come_in_pieces() {
        let whole = b"*3\r\n$7\r\nmessage\r\n$1\r\na\r\n$2\r\nhi\r\n:1\r\n";
        for end in 0..whole.len() - 4 {
            assert_eq!(parse_redis(&whole[..end]), Ok(None));
        }
        let (value, used) = parse_redis(whole).unwrap().unwrap();
        let parts = ["message", "a", "hi"].map(|part| Redis::Text(part.into()));
        assert_eq!(
            (value, used),
            (Redis::List(parts.to_vec()), whole.len() - 4)
        );
        assert!(parse_redis(b"-ERR no\r\n").is_err());

        let whole = b"MSG luckperms:update 1 4\r\n\0\x02hi\r\n";
        for end in 0..whole.len() {
            assert_eq!(parse_nats(&whole[..end]), Ok(None));
        }
        let hi = Nats::Message("hi".into());
        assert_eq!(parse_nats(whole), Ok(Some((hi, whole.len()))));
        assert_eq!(ascii_json(&json!("ä😀")), r#""\u00e4\ud83d\ude00""#);
    }

    /// Two servers, and the first one tells the second one something
    async fn check(first: Way, second: Way) {
        let first = Messages::new(first);
        let second = Messages::new(second);
        let target = Target::user(BOB, Some("Bob ☃"));
        let action = Action::new(CONSOLE_ID, CONSOLE_NAME, target, "parent add 'a'".into());
        let sent = [
            Message::Update,
            Message::User(BOB.into()),
            Message::Log(Box::new(action)),
            Message::Custom {
                channel: "a".into(),
                payload: "ü".into(),
            },
        ];
        let heard = RefCell::new(Vec::new());
        let own = RefCell::new(Vec::new());
        let talk = async {
            sleep(Duration::from_millis(1500)).await;
            for message in &sent {
                first.send(message).await.unwrap();
            }
            while heard.borrow().len() < sent.len() {
                sleep(Duration::from_millis(20)).await;
            }
            Ok(())
        };
        let listen = futures_util::future::join(
            second.listen(
                |message| heard.borrow_mut().push(message),
                |why| panic!("{why:?}"),
            ),
            first.listen(
                |message| own.borrow_mut().push(message),
                |why| panic!("{why:?}"),
            ),
        );
        let talk = within(Duration::from_secs(20), "the test", talk);
        match select(pin!(talk), pin!(listen)).await {
            Either::Left((result, _)) => result.unwrap(),
            Either::Right(_) => unreachable!(),
        }
        assert_eq!(*heard.borrow(), sent);
        assert!(own.borrow().is_empty(), "nobody hears himself");
    }

    #[test]
    fn servers_hear_each_other_in_a_network() {
        run(async {
            let puffcube = fake_puffcube().await;
            check(Way::Puffcube(puffcube.clone()), Way::Puffcube(puffcube)).await;
        });
    }

    fn sql(dialect: Dialect, name: &str) {
        run(async {
            if let Some(database) = database(name) {
                let store = || {
                    let store = SqlStore::new(dialect, name, &database).unwrap();
                    Way::Sql(Rc::new(store))
                };
                check(store(), store()).await;
            }
        });
    }

    #[test]
    fn servers_hear_each_other_with_postgresql() {
        sql(Dialect::Postgres, "postgresql");
    }

    #[test]
    fn servers_hear_each_other_with_mysql() {
        sql(Dialect::MySql, "mysql");
    }

    fn broker(name: &str) -> Option<Broker> {
        database(name).map(|database| Broker {
            address: database.address,
            username: database.username,
            password: database.password,
            token: String::new(),
        })
    }

    #[test]
    fn servers_hear_each_other_with_redis() {
        run(async {
            if let Some(broker) = broker("redis") {
                check(Way::Redis(broker.clone()), Way::Redis(broker)).await;
            }
        });
    }

    #[test]
    fn servers_hear_each_other_with_nats() {
        run(async {
            if let Some(broker) = broker("nats") {
                check(Way::Nats(broker.clone()), Way::Nats(broker)).await;
            }
        });
    }
}
