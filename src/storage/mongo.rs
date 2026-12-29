//! MongoDB, with the same collections as LuckPerms.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::lock::Mutex;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::bson::{Bson, Doc, bson};
use crate::core::action::{Action, Filter, Target, TargetKind};
use crate::core::config::Database;
use crate::core::context::ContextSet;
use crate::core::holder::{Group, NodeMap, Track, User};
use crate::core::node::Node;
use crate::core::random;
use crate::net::{self, Result, Stream, text, within};

const LIMIT: Duration = Duration::from_secs(15);
const MESSAGE: i32 = 2013;
/// More than MongoDB ever sends
const MAX_ANSWER: usize = 64 * 1024 * 1024;
/// The error when somebody else was faster to make a document
const DUPLICATE_KEY: i64 = 11000;

/// Where MongoDB is and who we are there
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    hosts: Vec<String>,
    username: String,
    password: String,
    database: String,
    /// The database that knows the user
    login_database: String,
}

fn decode(input: &str) -> String {
    let mut out = Vec::new();
    let mut rest = input.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let code = after
            .get(..2)
            .and_then(|code| std::str::from_utf8(code).ok())
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        match code {
            Some(code) if byte == b'%' => {
                out.push(code);
                rest = &after[2..];
            }
            _ => {
                out.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Place {
    fn new(config: &Database) -> Result<Self> {
        let uri = config.connection_uri.trim();
        if uri.is_empty() {
            return Ok(Self {
                hosts: vec![config.address.clone()],
                username: config.username.clone(),
                password: config.password.clone(),
                database: config.database.clone(),
                login_database: config.database.clone(),
            });
        }
        if uri.starts_with("mongodb+srv://") {
            return Err("puffperms cannot use addresses that start with mongodb+srv://".into());
        }
        let rest = uri
            .strip_prefix("mongodb://")
            .ok_or("the address of MongoDB has to start with mongodb://")?;
        let (rest, options) = rest.split_once('?').unwrap_or((rest, ""));
        let (place, database) = rest.split_once('/').unwrap_or((rest, ""));
        let (login, hosts) = place.rsplit_once('@').unwrap_or(("", place));
        let (username, password) = login.split_once(':').unwrap_or((login, ""));
        let mut login_database = None;
        for option in options.split('&') {
            match option.split_once('=') {
                Some(("authSource", value)) => login_database = Some(decode(value)),
                Some(("tls" | "ssl", "true")) => {
                    return Err("puffperms cannot use TLS to talk to MongoDB".into());
                }
                _ => {}
            }
        }
        let named = decode(database);
        Ok(Self {
            hosts: hosts.split(',').map(str::to_owned).collect(),
            username: decode(username),
            password: decode(password),
            login_database: login_database.unwrap_or_else(|| {
                if named.is_empty() {
                    "admin".into()
                } else {
                    named.clone()
                }
            }),
            database: if named.is_empty() {
                config.database.clone()
            } else {
                named
            },
        })
    }
}

/// The two ways to log in differ only in their hash
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hash {
    Sha1,
    Sha256,
}

impl Hash {
    fn mac(self, key: &[u8], data: &[u8]) -> Vec<u8> {
        fn with<M: Mac + hmac::digest::KeyInit>(key: &[u8], data: &[u8]) -> Vec<u8> {
            let mut mac = <M as Mac>::new_from_slice(key).expect("every length is a good key");
            mac.update(data);
            mac.finalize().into_bytes().to_vec()
        }
        match self {
            Self::Sha1 => with::<Hmac<Sha1>>(key, data),
            Self::Sha256 => with::<Hmac<Sha256>>(key, data),
        }
    }

    fn hash(self, data: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha1 => Sha1::digest(data).to_vec(),
            Self::Sha256 => Sha256::digest(data).to_vec(),
        }
    }

    fn stretch(self, password: &[u8], salt: &[u8], rounds: u32) -> Vec<u8> {
        match self {
            Self::Sha1 => pbkdf2::pbkdf2_hmac_array::<Sha1, 20>(password, salt, rounds).to_vec(),
            Self::Sha256 => {
                pbkdf2::pbkdf2_hmac_array::<Sha256, 32>(password, salt, rounds).to_vec()
            }
        }
    }
}

/// Our last message of the login, and what the server has to answer
fn scram_proof(
    hash: Hash,
    password: &str,
    nonce: &str,
    first: &str,
    challenge: &str,
) -> Result<(String, String)> {
    let part = |name: &str| {
        challenge
            .split(',')
            .find_map(|part| part.strip_prefix(name))
            .ok_or("MongoDB sent a strange answer to the login")
    };
    let their_nonce = part("r=")?;
    let salt = BASE64.decode(part("s=")?).map_err(text)?;
    let rounds: u32 = part("i=")?.parse().map_err(text)?;
    if !their_nonce.starts_with(nonce) || !(4096..=1_000_000).contains(&rounds) {
        return Err("MongoDB sent a strange answer to the login".into());
    }
    let salted = hash.stretch(password.as_bytes(), &salt, rounds);
    let client_key = hash.mac(&salted, b"Client Key");
    let without_proof = format!("c=biws,r={their_nonce}");
    let all = format!("{first},{challenge},{without_proof}");
    let signature = hash.mac(&hash.hash(&client_key), all.as_bytes());
    let proof: Vec<u8> = client_key
        .iter()
        .zip(&signature)
        .map(|(a, b)| a ^ b)
        .collect();
    let expected = hash.mac(&hash.mac(&salted, b"Server Key"), all.as_bytes());
    Ok((
        format!("{without_proof},p={}", BASE64.encode(proof)),
        format!("v={}", BASE64.encode(expected)),
    ))
}

/// Why a command did not work
enum Failure {
    Refused { code: i64, why: String },
    Broken(String),
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        let (Failure::Refused { why, .. } | Failure::Broken(why)) = failure;
        format!("MongoDB says: {why}")
    }
}

struct Client {
    stream: Stream,
    number: i32,
}

impl Client {
    async fn send(&mut self, database: &str, mut command: Doc) -> Result<Doc> {
        command.push("$db", database);
        self.number = self.number.wrapping_add(1);
        let mut body = Vec::new();
        for number in [self.number, 0, MESSAGE, 0] {
            body.extend(number.to_le_bytes());
        }
        body.push(0);
        command.write(&mut body);
        let length = i32::try_from(body.len() + 4).map_err(text)?;
        self.stream
            .write_all(&length.to_le_bytes())
            .await
            .map_err(text)?;
        self.stream.write_all(&body).await.map_err(text)?;
        self.stream.flush().await.map_err(text)?;

        let mut length = [0; 4];
        self.stream.read_exact(&mut length).await.map_err(text)?;
        let length = usize::try_from(i32::from_le_bytes(length)).unwrap_or(0);
        if !(21..=MAX_ANSWER).contains(&length) {
            return Err("a strange answer".into());
        }
        let mut answer = vec![0; length - 4];
        self.stream.read_exact(&mut answer).await.map_err(text)?;
        // Number, the number it answers, kind of message, flags and kind of section
        let (head, body) = answer.split_at(17);
        if head[8..12] != MESSAGE.to_le_bytes() || head[16] != 0 {
            return Err("a strange answer".into());
        }
        Doc::parse(body)
    }

    async fn run(&mut self, database: &str, command: Doc) -> Result<Doc, Failure> {
        let answer = self
            .send(database, command)
            .await
            .map_err(Failure::Broken)?;
        if answer.get("ok").and_then(Bson::as_bool) != Some(true) {
            let why = answer.text("errmsg").unwrap_or("no").to_owned();
            let code = answer.number("code").unwrap_or(0);
            // It is no longer the one that writes, or stops
            if matches!(code, 91 | 189 | 10107 | 11600 | 11602 | 13435 | 13436) {
                return Err(Failure::Broken(why));
            }
            return Err(Failure::Refused { code, why });
        }
        if let Some(error) = answer.list("writeErrors").first().and_then(Bson::as_doc) {
            return Err(Failure::Refused {
                code: error.number("code").unwrap_or(0),
                why: error.text("errmsg").unwrap_or("no").to_owned(),
            });
        }
        Ok(answer)
    }

    /// Connects to the host if it can write
    async fn open(place: &Place, host: &str) -> Result<Self> {
        let stream = net::connect(host, 27017).await?;
        let mut client = Self { stream, number: 0 };
        let user = format!("{}.{}", place.login_database, place.username);
        let mut hello = bson! { "hello" => 1 };
        let mut old_hello = bson! { "isMaster" => 1 };
        if !place.username.is_empty() {
            hello.push("saslSupportedMechs", user.as_str());
            old_hello.push("saslSupportedMechs", user.as_str());
        }
        let hello = match client.run("admin", hello).await {
            // From before MongoDB 5
            Err(Failure::Refused { .. }) => client.run("admin", old_hello).await?,
            result => result?,
        };
        let writes = ["isWritablePrimary", "ismaster"]
            .iter()
            .any(|key| hello.get(key).and_then(Bson::as_bool) == Some(true));
        if !writes {
            return Err(format!("{host} does not take changes"));
        }
        if !place.username.is_empty() {
            let new = hello
                .list("saslSupportedMechs")
                .contains(&Bson::from("SCRAM-SHA-256"));
            let hash = if new { Hash::Sha256 } else { Hash::Sha1 };
            client.login(place, hash).await?;
        }
        Ok(client)
    }

    async fn login(&mut self, place: &Place, hash: Hash) -> Result<()> {
        let mechanism = match hash {
            Hash::Sha1 => "SCRAM-SHA-1",
            Hash::Sha256 => "SCRAM-SHA-256",
        };
        let password = match hash {
            Hash::Sha1 => {
                let all = format!("{}:mongo:{}", place.username, place.password);
                random::hex(&md5::Md5::digest(all.as_bytes()))
            }
            Hash::Sha256 => place.password.clone(),
        };
        let nonce = random::code(32);
        let user = place.username.replace('=', "=3D").replace(',', "=2C");
        let first = format!("n={user},r={nonce}");
        let payload = |text: String| Bson::Binary(0, text.into_bytes());
        let start = bson! {
            "saslStart" => 1,
            "mechanism" => mechanism,
            "payload" => payload(format!("n,,{first}")),
            "options" => bson! { "skipEmptyExchange" => true },
        };
        let mut answer = self.run(&place.login_database, start).await?;
        let said = |answer: &Doc| match answer.get("payload") {
            Some(Bson::Binary(_, bytes)) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        };
        let (last, expected) = scram_proof(hash, &password, &nonce, &first, &said(&answer))?;
        let mut next = last;
        let mut checked = false;
        for _ in 0..3 {
            let id = answer.get("conversationId").cloned();
            let go_on = bson! {
                "saslContinue" => 1,
                "conversationId" => id.unwrap_or(Bson::Int32(1)),
                "payload" => payload(std::mem::take(&mut next)),
            };
            answer = self.run(&place.login_database, go_on).await?;
            checked |= said(&answer) == expected;
            if answer.get("done").and_then(Bson::as_bool) == Some(true) {
                return if checked {
                    Ok(())
                } else {
                    Err("this is not the MongoDB that knows the password".into())
                };
            }
        }
        Err("MongoDB did not finish the login".into())
    }
}

pub struct MongoStore {
    place: Place,
    prefix: String,
    client: Mutex<Option<Client>>,
}

fn write_node(node: &Node) -> Bson {
    let mut out = bson! { "key" => node.key(), "value" => node.value };
    if let Some(expiry) = node.expiry {
        out.push("expiry", expiry);
    }
    if !node.contexts.is_empty() {
        let contexts = node
            .contexts
            .iter()
            .map(|(key, value)| bson! { "key" => key, "value" => value }.into())
            .collect::<Vec<Bson>>();
        out.push("context", contexts);
    }
    out.into()
}

fn read_node(value: &Bson) -> Option<Node> {
    let doc = value.as_doc()?;
    let key = doc.text("permission").or_else(|| doc.text("key"))?;
    if key.is_empty() {
        return None;
    }
    let mut contexts = ContextSet::default();
    for key in ["server", "world"] {
        contexts.add(key, doc.text(key).unwrap_or_default());
    }
    for context in doc.list("context").iter().filter_map(Bson::as_doc) {
        contexts.add(
            context.text("key").unwrap_or_default(),
            context.text("value").unwrap_or_default(),
        );
    }
    let node = Node::new(key)
        .value(doc.get("value").and_then(Bson::as_bool).unwrap_or(true))
        .expiry(doc.number("expiry"))
        .contexts(contexts);
    Some(node)
}

fn read_nodes(doc: &Doc) -> NodeMap {
    doc.list("permissions")
        .iter()
        .filter_map(read_node)
        .collect()
}

fn write_nodes(nodes: &NodeMap) -> Bson {
    Bson::List(nodes.iter().map(write_node).collect())
}

fn read_user(id: &str, doc: &Doc) -> User {
    let mut user = User::new(id);
    user.username = doc
        .text("name")
        .filter(|name| !name.is_empty() && *name != "null")
        .map(str::to_owned);
    user.nodes = read_nodes(doc);
    user.set_primary_group(doc.text("primaryGroup").unwrap_or_default());
    user.give_default_if_needed();
    user
}

/// Every way to write this UUID
fn any_uuid(id: &str) -> Doc {
    bson! { "$in" => vec![Bson::uuid(id), Bson::standard_uuid(id), id.into()] }
}

fn read_action(doc: &Doc) -> Option<Action> {
    let (Some(source), Some(target)) = (doc.doc("source"), doc.doc("target")) else {
        // From an old LuckPerms
        return Some(Action {
            timestamp: doc.number("timestamp")?,
            source_id: doc.get("actor")?.as_uuid()?,
            source_name: doc.text("actorName")?.to_owned(),
            target: Target {
                kind: TargetKind::parse(doc.text("type")?)?,
                id: doc.get("acted").and_then(Bson::as_uuid),
                name: doc.text("actedName")?.to_owned(),
            },
            description: doc.text("action")?.to_owned(),
        });
    };
    Some(Action {
        timestamp: doc.number("timestamp")?,
        source_id: source.get("uniqueId")?.as_uuid()?,
        source_name: source.text("name")?.to_owned(),
        target: Target {
            kind: TargetKind::parse(target.text("type")?)?,
            id: target.get("uniqueId").and_then(Bson::as_uuid),
            name: target.text("name")?.to_owned(),
        },
        description: doc.text("description")?.to_owned(),
    })
}

fn escape_regex(input: &str) -> String {
    let mut out = String::new();
    for c in input.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl MongoStore {
    pub fn new(config: &Database) -> Result<Self> {
        Ok(Self {
            place: Place::new(config)?,
            prefix: config.collection_prefix.clone(),
            client: Mutex::new(None),
        })
    }

    fn collection(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }

    async fn open(&self) -> Result<Client> {
        let mut last = String::new();
        for host in &self.place.hosts {
            match within(
                LIMIT,
                "logging in to MongoDB",
                Client::open(&self.place, host),
            )
            .await
            {
                Ok(client) => return Ok(client),
                Err(why) => last = why,
            }
        }
        Err(last)
    }

    async fn run(&self, command: Doc) -> Result<Doc, Failure> {
        let mut slot = self.client.lock().await;
        loop {
            let (mut client, is_new) = match slot.take() {
                Some(client) => (client, false),
                None => (self.open().await.map_err(Failure::Broken)?, true),
            };
            let work = async { Ok(client.run(&self.place.database, command.clone()).await) };
            match within(LIMIT, "MongoDB", work)
                .await
                .map_err(Failure::Broken)?
            {
                // An old connection can be closed by now. A new one shows if the database is there
                Err(Failure::Broken(_)) if !is_new => {}
                Err(Failure::Broken(why)) => return Err(Failure::Broken(why)),
                result => {
                    *slot = Some(client);
                    return result;
                }
            }
        }
    }

    pub async fn prepare(&self) -> Result<()> {
        self.ping().await?;
        for (collection, field) in [
            ("uuid", "name"),
            ("users", "permissions.key"),
            ("groups", "permissions.key"),
        ] {
            let index = bson! {
                "key" => bson! { field => 1 },
                "name" => format!("{field}_1"),
            };
            // It only makes things faster, so it is no problem if that does not work
            let _ = self
                .run(bson! {
                    "createIndexes" => self.collection(collection),
                    "indexes" => vec![index.into()],
                })
                .await;
        }
        Ok(())
    }

    /// All documents that `command` finds
    async fn find(&self, collection: &str, filter: Doc, options: Doc) -> Result<Vec<Doc>> {
        let collection = self.collection(collection);
        let mut command = bson! { "find" => collection.as_str(), "filter" => filter };
        command.0.extend(options.0);
        let mut answer = self.run(command).await?;
        let mut out = Vec::new();
        loop {
            let cursor = answer.doc("cursor").ok_or("MongoDB found nothing at all")?;
            for batch in ["firstBatch", "nextBatch"] {
                out.extend(cursor.list(batch).iter().filter_map(Bson::as_doc).cloned());
            }
            let id = cursor.number("id").unwrap_or(0);
            if id == 0 {
                return Ok(out);
            }
            answer = self
                .run(bson! { "getMore" => id, "collection" => collection.as_str() })
                .await?;
        }
    }

    async fn find_one(&self, collection: &str, id: impl Into<Bson>) -> Result<Option<Doc>> {
        let filter = bson! { "_id" => id };
        let found = self
            .find(collection, filter, bson! { "limit" => 1 })
            .await?;
        Ok(found.into_iter().next())
    }

    /// Changes the first document that fits. Gives back whether there was one
    async fn update(
        &self,
        collection: &str,
        query: Doc,
        change: Doc,
        upsert: bool,
    ) -> Result<bool, Failure> {
        let update = bson! { "q" => query, "u" => change, "upsert" => upsert };
        let answer = self
            .run(bson! {
                "update" => self.collection(collection),
                "updates" => vec![update.into()],
            })
            .await?;
        Ok(answer.number("n").unwrap_or(0) > 0)
    }

    async fn delete(&self, collection: &str, query: Doc) -> Result<()> {
        let delete = bson! { "q" => query, "limit" => 0 };
        self.run(bson! {
            "delete" => self.collection(collection),
            "deletes" => vec![delete.into()],
        })
        .await?;
        Ok(())
    }

    /// Changes the nodes of a holder. If another server is faster, it starts again
    async fn change_nodes(
        &self,
        collection: &str,
        find: Bson,
        new_id: Bson,
        removed: &[Node],
        added: &[Node],
        all: &NodeMap,
        others: Doc,
    ) -> Result<()> {
        for _ in 0..20 {
            let old = self.find_one(collection, find.clone()).await?;
            let mut nodes = old.as_ref().map(read_nodes).unwrap_or_default();
            if old.is_none() {
                nodes = all.clone();
            }
            nodes.apply(removed, added);
            let mut set = bson! { "permissions" => write_nodes(&nodes) };
            set.0.extend(others.0.clone());
            let change = bson! { "$set" => set };
            let done = match &old {
                None => {
                    let query = bson! { "_id" => new_id.clone(), "permissions" => bson! { "$exists" => false } };
                    self.update(collection, query, change, true).await
                }
                Some(old) => {
                    let before = old.get("permissions").cloned();
                    let before = before.unwrap_or_else(|| bson! { "$exists" => false }.into());
                    let id = old.get("_id").cloned().unwrap_or(Bson::Null);
                    let query = bson! { "_id" => id, "permissions" => before };
                    self.update(collection, query, change, false).await
                }
            };
            match done {
                Ok(true) => return Ok(()),
                Ok(false)
                | Err(Failure::Refused {
                    code: DUPLICATE_KEY,
                    ..
                }) => {}
                Err(failure) => return Err(failure.into()),
            }
        }
        Err("other servers change this all the time".into())
    }

    pub async fn load_user(&self, id: &str) -> Result<Option<User>> {
        let found = self.find_one("users", any_uuid(id)).await?;
        Ok(found.map(|doc| read_user(id, &doc)))
    }

    pub async fn save_user(&self, before: &User, after: &User) -> Result<()> {
        let id = after.id.as_str();
        if after.is_default() {
            return self.delete("users", bson! { "_id" => any_uuid(id) }).await;
        }
        let (removed, added) = before.nodes.changes_to(&after.nodes);
        let others = bson! {
            "name" => after.username.as_deref().unwrap_or("null"),
            "primaryGroup" => after.stored_primary_group(),
        };
        self.change_nodes(
            "users",
            any_uuid(id).into(),
            Bson::uuid(id),
            &removed,
            &added,
            &after.nodes,
            others,
        )
        .await
    }

    pub async fn all_users(&self) -> Result<Vec<User>> {
        let users = self.find("users", Doc::default(), Doc::default()).await?;
        let users = users
            .iter()
            .filter_map(|doc| Some(read_user(&doc.get("_id")?.as_uuid()?, doc)));
        Ok(users.filter(|user| !user.is_default()).collect())
    }

    pub async fn load_groups(&self) -> Result<Vec<Group>> {
        let groups = self.find("groups", Doc::default(), Doc::default()).await?;
        let groups = groups.iter().filter_map(|doc| {
            let mut group = Group::new(doc.text("_id")?);
            group.nodes = read_nodes(doc);
            Some(group)
        });
        Ok(groups.collect())
    }

    pub async fn save_group(&self, before: &Group, after: &Group) -> Result<()> {
        let (removed, added) = before.nodes.changes_to(&after.nodes);
        let id = Bson::from(after.name.as_str());
        self.change_nodes(
            "groups",
            id.clone(),
            id,
            &removed,
            &added,
            &after.nodes,
            Doc::default(),
        )
        .await
    }

    pub async fn delete_group(&self, name: &str) -> Result<()> {
        self.delete("groups", bson! { "_id" => name }).await
    }

    pub async fn load_tracks(&self) -> Result<Vec<Track>> {
        let tracks = self.find("tracks", Doc::default(), Doc::default()).await?;
        let tracks = tracks.iter().filter_map(|doc| {
            let groups = doc.list("groups").iter().filter_map(Bson::as_text);
            Some(Track {
                name: doc.text("_id")?.to_lowercase(),
                groups: groups.map(str::to_owned).collect(),
            })
        });
        Ok(tracks.collect())
    }

    pub async fn save_track(&self, track: &Track) -> Result<()> {
        let groups: Vec<Bson> = track
            .groups
            .iter()
            .map(|group| group.as_str().into())
            .collect();
        let change = bson! { "$set" => bson! { "groups" => groups } };
        let query = bson! { "_id" => track.name.as_str() };
        self.update("tracks", query, change, true).await?;
        Ok(())
    }

    pub async fn delete_track(&self, name: &str) -> Result<()> {
        self.delete("tracks", bson! { "_id" => name }).await
    }

    pub async fn save_player(&self, id: &str, name: &str) -> Result<()> {
        let name = name.to_lowercase();
        let found = self.find_one("uuid", any_uuid(id)).await?;
        if found.as_ref().and_then(|doc| doc.text("name")) != Some(&name) {
            let known = found.and_then(|doc| doc.get("_id").cloned());
            let query = bson! { "_id" => known.unwrap_or_else(|| Bson::uuid(id)) };
            let change = bson! { "$set" => bson! { "name" => name.as_str() } };
            self.update("uuid", query, change, true).await?;
        }
        let others = bson! { "$nin" => any_uuid(id).list("$in").to_vec() };
        self.delete("uuid", bson! { "name" => name, "_id" => others })
            .await
    }

    pub async fn player_id(&self, name: &str) -> Result<Option<String>> {
        let filter = bson! { "name" => name.to_lowercase() };
        let found = self.find("uuid", filter, bson! { "limit" => 1 }).await?;
        Ok(found.first().and_then(|doc| doc.get("_id")?.as_uuid()))
    }

    pub async fn player_name(&self, id: &str) -> Result<Option<String>> {
        let found = self.find_one("uuid", any_uuid(id)).await?;
        let name = found.as_ref().and_then(|doc| doc.text("name"));
        Ok(name.filter(|name| *name != "null").map(str::to_owned))
    }

    pub async fn delete_player(&self, id: &str) -> Result<()> {
        self.delete("uuid", bson! { "_id" => any_uuid(id) }).await
    }

    pub async fn log(&self, action: &Action) -> Result<()> {
        let mut target = bson! {
            "type" => action.target.kind.name().to_uppercase(),
            "name" => action.target.name.as_str(),
        };
        if let Some(id) = &action.target.id {
            target.push("uniqueId", Bson::uuid(id));
        }
        let line = bson! {
            "timestamp" => action.timestamp,
            "source" => bson! {
                "uniqueId" => Bson::uuid(&action.source_id),
                "name" => action.source_name.as_str(),
            },
            "target" => target,
            "description" => action.description.as_str(),
        };
        self.run(bson! {
            "insert" => self.collection("action"),
            "documents" => vec![line.into()],
        })
        .await?;
        Ok(())
    }

    pub async fn log_page(
        &self,
        filter: &Filter,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Action>, usize)> {
        let mut query = Doc::default();
        if let Some(id) = &filter.source {
            query.push("source.uniqueId", any_uuid(id));
        }
        for (name, kind, key) in [
            (&filter.user, "USER", "target.uniqueId"),
            (&filter.group, "GROUP", "target.name"),
            (&filter.track, "TRACK", "target.name"),
        ] {
            if let Some(name) = name {
                query.push("target.type", kind);
                if kind == "USER" {
                    query.push(key, any_uuid(name));
                } else {
                    query.push(key, name.as_str());
                }
            }
        }
        if let Some(search) = &filter.search {
            let fields = ["source.name", "target.name", "description"].map(|field| {
                let pattern = bson! { "$regex" => escape_regex(search), "$options" => "i" };
                bson! { field => pattern }.into()
            });
            query.push("$or", fields.to_vec());
        }
        let count = self
            .run(bson! { "count" => self.collection("action"), "query" => query.clone() })
            .await?;
        let total = count.number("n").unwrap_or(0);
        let options = bson! {
            "sort" => bson! { "timestamp" => -1, "_id" => -1 },
            "skip" => i64::try_from(offset).map_err(text)?,
            // With 0, there would be no limit
            "limit" => i64::try_from(limit.max(1)).map_err(text)?,
        };
        let lines = self.find("action", query, options).await?;
        Ok((
            lines.iter().filter_map(read_action).collect(),
            usize::try_from(total).unwrap_or(0),
        ))
    }

    pub async fn ping(&self) -> Result<()> {
        self.run(bson! { "ping" => 1 }).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Backend;
    use super::super::tests::{BOB, check, run};
    use super::*;
    use crate::testing::database;

    #[test]
    fn addresses_are_read() {
        let config = Database {
            connection_uri: "mongodb://me:p%40ss@a:1,b/things?authSource=admin&x=y".into(),
            ..Database::default()
        };
        let place = Place::new(&config).unwrap();
        assert_eq!(place.hosts, ["a:1", "b"]);
        assert_eq!(place.password, "p@ss");
        assert_eq!(place.database, "things");
        assert_eq!(place.login_database, "admin");
        let secure = Database {
            connection_uri: "mongodb+srv://a".into(),
            ..Database::default()
        };
        assert!(Place::new(&secure).is_err());
    }

    #[test]
    fn the_login_is_like_in_the_standard() {
        // The example of RFC 7677
        let (last, expected) = scram_proof(
            Hash::Sha256,
            "pencil",
            "rOprNGfwEbeRWgbNEkqO",
            "n=user,r=rOprNGfwEbeRWgbNEkqO",
            "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096",
        )
        .unwrap();
        assert!(last.ends_with("p=dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="));
        assert_eq!(expected, "v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4=");
    }

    #[test]
    fn mongodb_keeps_everything() {
        run(async {
            for old_login in [false, true] {
                let Some(mut config) = database("mongodb") else {
                    return;
                };
                if old_login {
                    config.connection_uri = format!(
                        "mongodb://{}:{}@{}/puffperms-test?authSource=admin",
                        config.username, config.password, config.address
                    );
                } else {
                    config.database = "admin".into();
                }
                let store = MongoStore::new(&config).unwrap();
                store.prepare().await.unwrap();
                // Another program can write UUIDs in the normal way
                store
                    .run(bson! {
                        "insert" => store.collection("users"),
                        "documents" => vec![bson! {
                            "_id" => Bson::standard_uuid(BOB),
                            "name" => "Bob",
                            "permissions" => vec![bson! { "permission" => "old", "server" => "a" }.into()],
                        }.into()],
                    })
                    .await
                    .map_err(String::from)
                    .unwrap();
                let bob = store.load_user(BOB).await.unwrap().unwrap();
                let old = Node::new("old").contexts(ContextSet::default().with("server", "a"));
                assert!(bob.nodes.iter().any(|node| *node == old));
                let mut after = bob.clone();
                after.nodes.add(Node::new("new"));
                store.save_user(&bob, &after).await.unwrap();
                assert_eq!(store.all_users().await.unwrap(), [after.clone()]);
                store.save_user(&after, &User::new(BOB)).await.unwrap();
                check(&Backend::Mongo(store)).await;
            }
        });
    }
}
