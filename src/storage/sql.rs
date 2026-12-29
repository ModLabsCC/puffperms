//! PostgreSQL, MySQL and MariaDB, with the same tables as LuckPerms.
//!
//! The statements below are the same for all of them. `[players]` stands for the table with its
//! prefix, `"` quotes a column, `?` is a value and `==?` compares text byte by byte.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use futures_util::lock::Mutex;
use tokio_postgres::types::{FromSql, ToSql, Type};
use tokio_postgres::{Client, NoTls};

use super::mysql;
use crate::core::action::{Action, Filter, Target, TargetKind};
use crate::core::config::Database;
use crate::core::context::ContextSet;
use crate::core::holder::{Group, NodeMap, Track, User};
use crate::core::node::Node;
use crate::net::{self, Result, within};

const LIMIT: Duration = Duration::from_secs(15);
/// How many rows go into the database with one statement
const ROWS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    /// MySQL and MariaDB
    MySql,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Param {
    Text(String),
    Int(i64),
    Bool(bool),
}

impl From<&str> for Param {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<i64> for Param {
    fn from(number: i64) -> Self {
        Self::Int(number)
    }
}

impl From<bool> for Param {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

/// Every value of a row as text
pub type Row = Vec<Option<String>>;

pub struct Statement {
    sql: String,
    params: Vec<Param>,
}

pub fn statement(sql: impl Into<String>, params: impl IntoIterator<Item = Param>) -> Statement {
    Statement {
        sql: sql.into(),
        params: params.into_iter().collect(),
    }
}

/// Why a statement did not work
pub enum Failure {
    /// The database does not want it. The connection still works
    Refused(String),
    /// The connection is gone
    Broken(String),
}

enum Connection {
    Postgres(Client),
    MySql(mysql::Client),
}

/// A value of PostgreSQL as text
struct Cell(String);

impl<'a> FromSql<'a> for Cell {
    fn from_sql(
        kind: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        Ok(Self(match *kind {
            Type::BOOL => bool::from_sql(kind, raw)?.to_string(),
            Type::INT2 => i16::from_sql(kind, raw)?.to_string(),
            Type::INT4 => i32::from_sql(kind, raw)?.to_string(),
            Type::INT8 => i64::from_sql(kind, raw)?.to_string(),
            _ => std::str::from_utf8(raw)?.to_owned(),
        }))
    }

    fn accepts(_: &Type) -> bool {
        true
    }
}

fn postgres_failure(error: &tokio_postgres::Error) -> Failure {
    match error.as_db_error() {
        // The database stops or restarts
        Some(db) if db.code().code().starts_with("57P") => Failure::Broken(db.message().to_owned()),
        Some(db) => Failure::Refused(db.message().to_owned()),
        None if error.is_closed() => Failure::Broken("the database closed the connection".into()),
        None => {
            // The text of the error alone does not say what happened
            let cause = std::error::Error::source(error).map(|cause| format!(": {cause}"));
            Failure::Broken(format!("{error}{}", cause.unwrap_or_default()))
        }
    }
}

/// Connects to PostgreSQL. The second part has to run for as long as the client is used
pub async fn postgres(
    database: &Database,
) -> Result<(
    Client,
    tokio_postgres::Connection<net::Stream, tokio_postgres::tls::NoTlsStream>,
)> {
    let stream = net::connect(&database.address, 5432).await?;
    let mut config = tokio_postgres::Config::new();
    config
        .user(&database.username)
        .dbname(&database.database)
        .application_name("puffperms");
    if !database.password.is_empty() {
        config.password(&database.password);
    }
    within(LIMIT, "logging in to PostgreSQL", async {
        config.connect_raw(stream, NoTls).await.map_err(|error| {
            let (Failure::Refused(why) | Failure::Broken(why)) = postgres_failure(&error);
            format!("PostgreSQL does not let us in: {why}")
        })
    })
    .await
}

impl Connection {
    async fn open(dialect: Dialect, database: &Database) -> Result<Self> {
        match dialect {
            Dialect::Postgres => {
                let (client, connection) = postgres(database).await?;
                net::spawn(async move {
                    // The client gives the same error to whoever uses it
                    let _ = connection.await;
                });
                Ok(Self::Postgres(client))
            }
            Dialect::MySql => {
                let stream = net::connect(&database.address, 3306).await?;
                let login = mysql::Client::login(
                    stream,
                    &database.username,
                    &database.password,
                    &database.database,
                );
                within(LIMIT, "logging in to MySQL", login)
                    .await
                    .map(Self::MySql)
            }
        }
    }

    async fn query(&mut self, sql: &str, params: &[Param]) -> Result<Vec<Row>, Failure> {
        match self {
            Self::Postgres(client) => {
                let params: Vec<&(dyn ToSql + Sync)> = params
                    .iter()
                    .map(|param| match param {
                        Param::Text(text) => text as &(dyn ToSql + Sync),
                        Param::Int(number) => number,
                        Param::Bool(value) => value,
                    })
                    .collect();
                let rows = client
                    .query(sql, &params)
                    .await
                    .map_err(|error| postgres_failure(&error))?;
                rows.iter()
                    .map(|row| {
                        (0..row.len())
                            .map(|at| {
                                let cell: Result<Option<Cell>, _> = row.try_get(at);
                                cell.map(|cell| cell.map(|cell| cell.0))
                            })
                            .collect::<Result<Row, _>>()
                            .map_err(|error| postgres_failure(&error))
                    })
                    .collect()
            }
            Self::MySql(client) => client.query(&mysql::fill_in(sql, params)).await,
        }
    }

    /// Does everything or nothing
    async fn run(&mut self, statements: &[(String, &[Param])]) -> Result<Vec<Vec<Row>>, Failure> {
        let single = statements.len() == 1;
        if !single {
            self.query("BEGIN", &[]).await?;
        }
        let mut out = Vec::with_capacity(statements.len());
        for (sql, params) in statements {
            match self.query(sql, params).await {
                Ok(rows) => out.push(rows),
                Err(Failure::Refused(why)) => {
                    if !single {
                        self.query("ROLLBACK", &[]).await?;
                    }
                    return Err(Failure::Refused(why));
                }
                Err(failure) => return Err(failure),
            }
        }
        if !single {
            self.query("COMMIT", &[]).await?;
        }
        Ok(out)
    }
}

pub struct SqlStore {
    dialect: Dialect,
    name: String,
    database: Database,
    connection: Mutex<Option<Connection>>,
    /// How long a name can be. LuckPerms made this column for the 16 letters of Java
    name_length: Rc<RefCell<Option<usize>>>,
}

fn cut(text: &str, length: usize) -> &str {
    text.char_indices()
        .nth(length)
        .map_or(text, |(end, _)| &text[..end])
}

/// The values of a node for its columns
fn node_params(holder: &str, node: &Node) -> [Param; 7] {
    let first = |key: &str| {
        node.contexts
            .values(key)
            .first()
            .map(|&value| value.to_owned())
    };
    let (server, world) = (first("server"), first("world"));
    let taken = |key: &str, value: &str| {
        key == "server" && server.as_deref() == Some(value)
            || key == "world" && world.as_deref() == Some(value)
    };
    let others: ContextSet = node
        .contexts
        .iter()
        .filter(|(key, value)| !taken(key, value))
        .collect();
    [
        holder.into(),
        node.key().into(),
        node.value.into(),
        server.as_deref().unwrap_or("global").into(),
        world.as_deref().unwrap_or("global").into(),
        node.expiry.unwrap_or(0).into(),
        others.to_json().to_string().as_str().into(),
    ]
}

fn column(row: &Row, at: usize) -> &str {
    row.get(at).and_then(Option::as_deref).unwrap_or_default()
}

/// Reads permission, value, server, world, expiry and contexts from `at` on
fn read_node(row: &Row, at: usize) -> Option<Node> {
    let key = column(row, at);
    if key.is_empty() {
        return None;
    }
    let mut contexts = ContextSet::from_json_str(column(row, at + 5));
    contexts.add("server", column(row, at + 2));
    contexts.add("world", column(row, at + 3));
    let expiry = column(row, at + 4)
        .parse()
        .ok()
        .filter(|&expiry| expiry > 0);
    let node = Node::new(key)
        .value(matches!(column(row, at + 1), "1" | "true"))
        .expiry(expiry)
        .contexts(contexts);
    Some(node)
}

fn known_name(name: &str) -> Option<String> {
    (!name.is_empty() && name != "null").then(|| name.to_owned())
}

const NODE_COLUMNS: &str = "permission, value, server, world, expiry, contexts";

impl SqlStore {
    pub fn new(dialect: Dialect, name: &str, database: &Database) -> Result<Self> {
        let prefix = &database.table_prefix;
        if !prefix
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        {
            return Err(format!("{prefix} cannot be the start of a table's name"));
        }
        Ok(Self {
            dialect,
            name: name.to_owned(),
            database: database.clone(),
            connection: Mutex::new(None),
            name_length: Rc::default(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    /// Writes a statement the way this database wants it
    fn translate(&self, sql: &str) -> String {
        let quote = match self.dialect {
            Dialect::Postgres => '"',
            Dialect::MySql => '`',
        };
        let mut out = String::with_capacity(sql.len() + 32);
        let mut number = 0;
        let mut rest = sql;
        while let Some(c) = rest.chars().next() {
            if let Some(after) = rest.strip_prefix("==?") {
                // MySQL thinks that "A" and "a " are the same
                if self.dialect == Dialect::MySql {
                    let start = out.rfind(' ').map_or(0, |at| at + 1);
                    let column = out.split_off(start);
                    out += &format!("CAST({column} AS BINARY)=CAST(? AS BINARY)");
                } else {
                    number += 1;
                    out += &format!("=${number}");
                }
                rest = after;
                continue;
            }
            match c {
                '[' => {
                    out.push(quote);
                    out += &self.database.table_prefix;
                }
                ']' | '"' => out.push(quote),
                '?' if self.dialect == Dialect::Postgres => {
                    number += 1;
                    out += &format!("${number}");
                }
                c => out.push(c),
            }
            rest = &rest[c.len_utf8()..];
        }
        out
    }

    /// Runs all of them, or none if one does not work
    pub async fn run(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>> {
        let translated: Vec<(String, &[Param])> = statements
            .iter()
            .map(|statement| (self.translate(&statement.sql), &statement.params[..]))
            .collect();
        let mut slot = self.connection.lock().await;
        loop {
            // It only goes back if it still works
            let (mut connection, is_new) = match slot.take() {
                Some(connection) => (connection, false),
                None => (Connection::open(self.dialect, &self.database).await?, true),
            };
            let work = async { Ok(connection.run(&translated).await) };
            match within(LIMIT, "the database", work).await? {
                Ok(rows) => {
                    *slot = Some(connection);
                    return Ok(rows);
                }
                Err(Failure::Refused(why)) => {
                    *slot = Some(connection);
                    return Err(format!("{} says: {why}", self.name));
                }
                Err(Failure::Broken(why)) if is_new => {
                    return Err(format!("lost the connection to {}: {why}", self.name));
                }
                // An old connection can be closed by now. A new one shows if the database is there
                Err(Failure::Broken(_)) => {}
            }
        }
    }

    pub async fn query(
        &self,
        sql: &str,
        params: impl IntoIterator<Item = Param>,
    ) -> Result<Vec<Row>> {
        let mut out = self.run(vec![statement(sql, params)]).await?;
        Ok(out.pop().unwrap_or_default())
    }

    /// Makes the tables that are missing
    pub async fn prepare(&self) -> Result<()> {
        let nodes = "permission VARCHAR(200) NOT NULL, value BOOL NOT NULL, \
                     server VARCHAR(36) NOT NULL, world VARCHAR(64) NOT NULL, \
                     expiry BIGINT NOT NULL, contexts VARCHAR(200) NOT NULL";
        let tables = [
            (
                "user_permissions",
                format!("id #, uuid VARCHAR(36) NOT NULL, {nodes}"),
                "uuid",
            ),
            (
                "group_permissions",
                format!("id #, name VARCHAR(36) NOT NULL, {nodes}"),
                "name",
            ),
            (
                "players",
                "uuid VARCHAR(36) NOT NULL PRIMARY KEY, username VARCHAR(32) NOT NULL, \
                 primary_group VARCHAR(36) NOT NULL"
                    .to_owned(),
                "username",
            ),
            (
                "groups",
                "name VARCHAR(36) NOT NULL PRIMARY KEY".to_owned(),
                "",
            ),
            (
                "actions",
                "id #, time BIGINT NOT NULL, actor_uuid VARCHAR(36) NOT NULL, \
                 actor_name VARCHAR(100) NOT NULL, type CHAR(1) NOT NULL, \
                 acted_uuid VARCHAR(36) NOT NULL, acted_name VARCHAR(36) NOT NULL, \
                 action VARCHAR(300) NOT NULL"
                    .to_owned(),
                "",
            ),
            (
                "tracks",
                "name VARCHAR(36) NOT NULL PRIMARY KEY, \"groups\" TEXT NOT NULL".to_owned(),
                "",
            ),
        ];
        let mut statements = Vec::new();
        if self.dialect == Dialect::Postgres {
            // Several servers can start at the same time
            statements.push(statement(
                "SELECT 1 FROM (SELECT pg_advisory_xact_lock(7821346)) AS waiting",
                [],
            ));
        }
        for (table, columns, index) in tables {
            let create = format!("CREATE TABLE IF NOT EXISTS [{table}] ({columns}");
            match self.dialect {
                Dialect::Postgres => {
                    let create = create.replace('#', "SERIAL PRIMARY KEY");
                    statements.push(statement(format!("{create})"), []));
                    if !index.is_empty() {
                        let sql = format!(
                            "CREATE INDEX IF NOT EXISTS [{table}_{index}] ON [{table}] ({index})"
                        );
                        statements.push(statement(sql, []));
                    }
                }
                Dialect::MySql => {
                    let mut create = create.replace('#', "INT AUTO_INCREMENT NOT NULL PRIMARY KEY");
                    if !index.is_empty() {
                        create += &format!(", INDEX [{table}_{index}] ({index})");
                    }
                    statements.push(statement(
                        format!("{create}) DEFAULT CHARSET = utf8mb4"),
                        [],
                    ));
                }
            }
        }
        self.run(statements).await?;
        self.name_length().await.map(|_| ())
    }

    async fn name_length(&self) -> Result<usize> {
        if let Some(length) = *self.name_length.borrow() {
            return Ok(length);
        }
        let schema = match self.dialect {
            Dialect::Postgres => "current_schema()",
            Dialect::MySql => "DATABASE()",
        };
        let sql = format!(
            "SELECT character_maximum_length FROM information_schema.columns \
             WHERE table_schema={schema} AND table_name=? AND column_name='username'"
        );
        let table = format!("{}players", self.database.table_prefix);
        let rows = self.query(&sql, [table.as_str().into()]).await?;
        let length = rows
            .first()
            .and_then(|row| column(row, 0).parse().ok())
            .unwrap_or(16);
        *self.name_length.borrow_mut() = Some(length);
        Ok(length)
    }

    /// A name the way the table has it
    async fn stored_name(&self, name: &str) -> Result<String> {
        Ok(cut(&name.to_lowercase(), self.name_length().await?).to_owned())
    }

    /// The statements that save the nodes of a holder
    fn node_changes(
        table: &str,
        key: &str,
        holder: &str,
        removed: &[Node],
        added: &[Node],
    ) -> Vec<Statement> {
        let mut out = Vec::new();
        // What gets added goes away first, so that it is never there twice
        for node in removed.iter().chain(added) {
            let sql = format!(
                "DELETE FROM [{table}] WHERE {key}=? AND permission==? AND value=? AND server=? \
                 AND world=? AND expiry=? AND contexts=?"
            );
            out.push(statement(sql, node_params(holder, node)));
        }
        for nodes in added.chunks(ROWS) {
            let rows = vec!["(?, ?, ?, ?, ?, ?, ?)"; nodes.len()].join(", ");
            let sql = format!("INSERT INTO [{table}] ({key}, {NODE_COLUMNS}) VALUES {rows}");
            let params = nodes.iter().flat_map(|node| node_params(holder, node));
            out.push(statement(sql, params));
        }
        out
    }

    /// `INSERT`, or this change if the key is already there
    fn or_update(&self, key: &str, column: &str) -> String {
        match self.dialect {
            Dialect::Postgres => {
                format!("ON CONFLICT ({key}) DO UPDATE SET {column}=EXCLUDED.{column}")
            }
            Dialect::MySql => format!("ON DUPLICATE KEY UPDATE {column}=VALUES({column})"),
        }
    }

    pub async fn load_user(&self, id: &str) -> Result<Option<User>> {
        let nodes = format!("SELECT {NODE_COLUMNS} FROM [user_permissions] WHERE uuid=?");
        let player = "SELECT username, primary_group FROM [players] WHERE uuid=?";
        let results = self
            .run(vec![
                statement(nodes, [id.into()]),
                statement(player, [id.into()]),
            ])
            .await?;
        let player = results[1].first();
        if results[0].is_empty() && player.is_none() {
            return Ok(None);
        }
        let nodes = results[0].iter().filter_map(|row| read_node(row, 0));
        let mut user = User::new(id);
        user.nodes = nodes.collect();
        if let Some(player) = player {
            user.username = known_name(column(player, 0));
            user.set_primary_group(column(player, 1));
        }
        user.give_default_if_needed();
        Ok(Some(user))
    }

    pub async fn save_user(&self, before: &User, after: &User) -> Result<()> {
        let id = after.id.as_str();
        if after.is_default() {
            let delete = "DELETE FROM [user_permissions] WHERE uuid=?";
            let update = "UPDATE [players] SET primary_group='default' WHERE uuid=?";
            self.run(vec![
                statement(delete, [id.into()]),
                statement(update, [id.into()]),
            ])
            .await?;
            return Ok(());
        }
        let (removed, mut added) = before.nodes.changes_to(&after.nodes);
        if before.is_default() {
            // The group default is not in the database until there is something else
            added = after.nodes.to_vec();
        }
        let mut statements = Self::node_changes("user_permissions", "uuid", id, &removed, &added);
        let name = self
            .stored_name(after.username.as_deref().unwrap_or("null"))
            .await?;
        let player = format!(
            "INSERT INTO [players] (uuid, username, primary_group) VALUES (?, ?, ?) {}",
            self.or_update("uuid", "primary_group")
        );
        statements.push(statement(
            player,
            [
                id.into(),
                name.as_str().into(),
                after.stored_primary_group().into(),
            ],
        ));
        self.run(statements).await.map(|_| ())
    }

    pub async fn all_users(&self) -> Result<Vec<User>> {
        let nodes = format!("SELECT uuid, {NODE_COLUMNS} FROM [user_permissions]");
        let players = "SELECT uuid, username, primary_group FROM [players] \
                       WHERE uuid IN (SELECT uuid FROM [user_permissions])";
        let results = self
            .run(vec![statement(nodes, []), statement(players, [])])
            .await?;
        let mut all: BTreeMap<&str, Vec<Node>> = BTreeMap::new();
        for row in &results[0] {
            let nodes = all.entry(column(row, 0)).or_default();
            nodes.extend(read_node(row, 1));
        }
        let players: BTreeMap<&str, &Row> =
            results[1].iter().map(|row| (column(row, 0), row)).collect();
        let users = all.into_iter().map(|(id, nodes)| {
            let mut user = User::new(id);
            user.nodes = nodes.into_iter().collect();
            if let Some(player) = players.get(id) {
                user.username = known_name(column(player, 1));
                user.set_primary_group(column(player, 2));
            }
            user.give_default_if_needed();
            user
        });
        Ok(users.filter(|user| !user.is_default()).collect())
    }

    pub async fn load_groups(&self) -> Result<Vec<Group>> {
        let nodes = format!("SELECT name, {NODE_COLUMNS} FROM [group_permissions]");
        let results = self
            .run(vec![
                statement("SELECT name FROM [groups]", []),
                statement(nodes, []),
            ])
            .await?;
        let mut all: BTreeMap<String, Vec<Node>> = results[0]
            .iter()
            .map(|row| (column(row, 0).to_lowercase(), Vec::new()))
            .collect();
        for row in &results[1] {
            // Without its name in the other table, the group was deleted
            if let Some(nodes) = all.get_mut(&column(row, 0).to_lowercase()) {
                nodes.extend(read_node(row, 1));
            }
        }
        let groups = all.into_iter().map(|(name, nodes)| {
            let mut group = Group::new(&name);
            group.nodes = nodes.into_iter().collect::<NodeMap>();
            group
        });
        Ok(groups.collect())
    }

    pub async fn save_group(&self, before: &Group, after: &Group) -> Result<()> {
        let (removed, added) = before.nodes.changes_to(&after.nodes);
        let name = after.name.as_str();
        let insert = format!(
            "INSERT INTO [groups] (name) VALUES (?) {}",
            self.or_update("name", "name")
        );
        let mut statements = vec![statement(insert, [name.into()])];
        statements.extend(Self::node_changes(
            "group_permissions",
            "name",
            name,
            &removed,
            &added,
        ));
        self.run(statements).await.map(|_| ())
    }

    pub async fn delete_group(&self, name: &str) -> Result<()> {
        let nodes = "DELETE FROM [group_permissions] WHERE name=?";
        let group = "DELETE FROM [groups] WHERE name=?";
        self.run(vec![
            statement(nodes, [name.into()]),
            statement(group, [name.into()]),
        ])
        .await
        .map(|_| ())
    }

    pub async fn load_tracks(&self) -> Result<Vec<Track>> {
        let rows = self
            .query("SELECT name, \"groups\" FROM [tracks]", [])
            .await?;
        let tracks = rows.iter().map(|row| Track {
            name: column(row, 0).to_lowercase(),
            groups: serde_json::from_str(column(row, 1)).unwrap_or_default(),
        });
        Ok(tracks.collect())
    }

    pub async fn save_track(&self, track: &Track) -> Result<()> {
        let sql = format!(
            "INSERT INTO [tracks] (name, \"groups\") VALUES (?, ?) {}",
            self.or_update("name", "\"groups\"")
        );
        let groups = serde_json::json!(track.groups).to_string();
        self.query(&sql, [track.name.as_str().into(), groups.as_str().into()])
            .await
            .map(|_| ())
    }

    pub async fn delete_track(&self, name: &str) -> Result<()> {
        self.query("DELETE FROM [tracks] WHERE name=?", [name.into()])
            .await
            .map(|_| ())
    }

    pub async fn save_player(&self, id: &str, name: &str) -> Result<()> {
        let name = self.stored_name(name).await?;
        let player = format!(
            "INSERT INTO [players] (uuid, username, primary_group) VALUES (?, ?, 'default') {}",
            self.or_update("uuid", "username")
        );
        let others = "DELETE FROM [players] WHERE username=? AND NOT uuid=?";
        self.run(vec![
            statement(player, [id.into(), name.as_str().into()]),
            statement(others, [name.as_str().into(), id.into()]),
        ])
        .await
        .map(|_| ())
    }

    pub async fn player_id(&self, name: &str) -> Result<Option<String>> {
        let name = self.stored_name(name).await?;
        let sql = "SELECT uuid FROM [players] WHERE username=?";
        let rows = self.query(sql, [name.as_str().into()]).await?;
        Ok(rows.first().map(|row| column(row, 0).to_owned()))
    }

    pub async fn player_name(&self, id: &str) -> Result<Option<String>> {
        let sql = "SELECT username FROM [players] WHERE uuid=?";
        let rows = self.query(sql, [id.into()]).await?;
        Ok(rows.first().and_then(|row| known_name(column(row, 0))))
    }

    pub async fn delete_player(&self, id: &str) -> Result<()> {
        self.query("DELETE FROM [players] WHERE uuid=?", [id.into()])
            .await
            .map(|_| ())
    }

    pub async fn log(&self, action: &Action) -> Result<()> {
        let sql = "INSERT INTO [actions] \
                   (time, actor_uuid, actor_name, type, acted_uuid, acted_name, action) \
                   VALUES (?, ?, ?, ?, ?, ?, ?)";
        let target = &action.target;
        let params = [
            action.timestamp.into(),
            action.source_id.as_str().into(),
            cut(&action.source_name, 100).into(),
            target.kind.letter().into(),
            target.id.as_deref().unwrap_or("null").into(),
            cut(&target.name, 36).into(),
            cut(&action.description, 300).into(),
        ];
        self.query(sql, params).await.map(|_| ())
    }

    pub async fn log_page(
        &self,
        filter: &Filter,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Action>, usize)> {
        let mut conditions = vec!["1=1"];
        let mut params: Vec<Param> = Vec::new();
        for (value, condition) in [
            (&filter.source, "actor_uuid=?"),
            (&filter.user, "type='U' AND acted_uuid=?"),
            (&filter.group, "type='G' AND acted_name=?"),
            (&filter.track, "type='T' AND acted_name=?"),
        ] {
            if let Some(value) = value {
                conditions.push(condition);
                params.push(value.as_str().into());
            }
        }
        if let Some(search) = &filter.search {
            conditions.push(
                "(LOWER(actor_name) LIKE ? ESCAPE '!' OR LOWER(acted_name) LIKE ? ESCAPE '!' \
                 OR LOWER(action) LIKE ? ESCAPE '!')",
            );
            let mut pattern = "%".to_owned();
            for c in search.to_lowercase().chars() {
                if matches!(c, '!' | '%' | '_') {
                    pattern.push('!');
                }
                pattern.push(c);
            }
            pattern.push('%');
            params.extend(std::iter::repeat_n(Param::Text(pattern), 3));
        }
        let conditions = conditions.join(" AND ");
        let count = format!("SELECT COUNT(*) FROM [actions] WHERE {conditions}");
        let lines = format!(
            "SELECT time, actor_uuid, actor_name, type, acted_uuid, acted_name, action \
             FROM [actions] WHERE {conditions} ORDER BY time DESC, id DESC \
             LIMIT {limit} OFFSET {offset}"
        );
        let results = self
            .run(vec![
                statement(count, params.clone()),
                statement(lines, params),
            ])
            .await?;
        let total = results[0]
            .first()
            .and_then(|row| column(row, 0).parse().ok())
            .unwrap_or(0);
        let actions = results[1].iter().filter_map(|row| {
            let id = column(row, 4);
            Some(Action {
                timestamp: column(row, 0).parse().ok()?,
                source_id: column(row, 1).to_owned(),
                source_name: column(row, 2).to_owned(),
                target: Target {
                    kind: TargetKind::parse(column(row, 3))?,
                    id: (id != "null").then(|| id.to_owned()),
                    name: column(row, 5).to_owned(),
                },
                description: column(row, 6).to_owned(),
            })
        });
        Ok((actions.collect(), total))
    }

    pub async fn ping(&self) -> Result<()> {
        self.query("SELECT 1", []).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Backend;
    use super::super::tests::{check, run};
    use super::*;
    use crate::testing::database;

    #[test]
    fn statements_are_translated() {
        let database = Database {
            table_prefix: "lp_".into(),
            ..Database::default()
        };
        let sql = "DELETE FROM [groups] WHERE name=? AND permission==? AND \"a\"=?";
        let translate = |dialect| {
            let store = SqlStore::new(dialect, "", &database).unwrap();
            store.translate(sql)
        };
        assert_eq!(
            translate(Dialect::Postgres),
            "DELETE FROM \"lp_groups\" WHERE name=$1 AND permission=$2 AND \"a\"=$3"
        );
        assert_eq!(
            translate(Dialect::MySql),
            "DELETE FROM `lp_groups` WHERE name=? AND \
             CAST(permission AS BINARY)=CAST(? AS BINARY) AND `a`=?"
        );
        let bad = Database {
            table_prefix: "a`b".into(),
            ..Database::default()
        };
        assert!(SqlStore::new(Dialect::MySql, "", &bad).is_err());
    }

    async fn test(dialect: Dialect, name: &str) {
        let Some(database) = database(name) else {
            return;
        };
        let store = SqlStore::new(dialect, name, &database).unwrap();
        store.prepare().await.unwrap();
        store.prepare().await.unwrap();
        assert_eq!(store.name_length().await.unwrap(), 32);
        // A mistake does not leave half of the work behind
        let insert = "INSERT INTO [groups] (name) VALUES (?)";
        let result = store
            .run(vec![
                statement(insert, ["half".into()]),
                statement("SELECT nothing FROM [groups]", []),
            ])
            .await;
        assert!(result.is_err());
        let all = Backend::Sql(std::rc::Rc::new(store));
        check(&all).await;
        let Backend::Sql(store) = all else {
            unreachable!()
        };
        // Case and spaces make a difference
        let mut before = Group::new("exact");
        before.nodes = [Node::new("prefix.1.&cA"), Node::new("prefix.1.&ca ")]
            .into_iter()
            .collect();
        store.save_group(&Group::default(), &before).await.unwrap();
        let mut after = before.clone();
        after.nodes.remove_exact(&Node::new("prefix.1.&cA"));
        store.save_group(&before, &after).await.unwrap();
        let groups = store.load_groups().await.unwrap();
        assert!(groups.contains(&after));
        // A connection that somebody closed is no problem
        let close = match dialect {
            Dialect::Postgres => "SELECT pg_terminate_backend(pg_backend_pid())",
            Dialect::MySql => "KILL CONNECTION_ID()",
        };
        let _ = store.query(close, []).await;
        store.ping().await.unwrap();
    }

    #[test]
    fn postgresql_keeps_everything() {
        run(test(Dialect::Postgres, "postgresql"));
    }

    #[test]
    fn mysql_keeps_everything() {
        run(test(Dialect::MySql, "mysql"));
    }

    #[test]
    fn mariadb_keeps_everything() {
        run(test(Dialect::MySql, "mariadb"));
    }
}
