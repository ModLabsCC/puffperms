//! Puffcube's own services, which every server there reaches without a key.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::net::{Reply, Result, connect, request};

pub const ADDRESS: &str = "http://127.0.0.1:8080";
const LIMIT: Duration = Duration::from_secs(15);
/// Says that the permissions of this server are not in its folder
const MEMORY: &str = "network.txt";

/// The agent of Puffcube that this server talks to
#[derive(Clone, Debug)]
pub struct Puffcube {
    pub address: String,
}

/// Where this server is
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The name inside the network, such as `bedwars-2`
    pub name: String,
    /// The group, such as `bedwars`. Empty for a single server
    pub group: String,
}

impl Place {
    /// What permissions with `server=…` mean here
    pub fn server_context(&self) -> &str {
        if self.group.is_empty() {
            &self.name
        } else {
            &self.group
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Network(Place),
    /// A server on Puffcube that is in no network
    Alone,
    /// Somewhere else
    Nothing,
}

/// An error with its short name, such as `newer`
pub enum Problem {
    Named(String),
    Other(String),
}

impl From<Problem> for String {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Named(name) => format!("Puffcube answered: {name}"),
            Problem::Other(error) => format!("cannot reach Puffcube: {error}"),
        }
    }
}

impl Default for Puffcube {
    fn default() -> Self {
        Self {
            address: ADDRESS.to_owned(),
        }
    }
}

impl Puffcube {
    async fn ask(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        limit: Duration,
    ) -> Result<Reply> {
        let url = format!("{}{path}", self.address);
        let headers: &[(&str, &str)] = if body.is_some() {
            &[("content-type", "application/json")]
        } else {
            &[]
        };
        let body = body.map(|body| body.to_string().into_bytes());
        request(method, &url, headers, body, limit).await
    }

    async fn json(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        limit: Duration,
    ) -> Result<Value, Problem> {
        let reply = self
            .ask(method, path, body, limit)
            .await
            .map_err(Problem::Other)?;
        if reply.is_ok() {
            if reply.body.is_empty() {
                return Ok(Value::Null);
            }
            return reply.json().map_err(Problem::Other);
        }
        let name = reply
            .json()
            .ok()
            .and_then(|answer| answer["error"].as_str().map(str::to_owned));
        Err(name.map_or_else(
            || Problem::Other(format!("status {}", reply.status)),
            Problem::Named,
        ))
    }

    /// Looks whether this server is on Puffcube. Something else can use the same port on other
    /// computers, so only a well known answer counts
    pub async fn find(&self) -> Found {
        // Most servers are not there. This way, Puffkin does not write that down as an error
        let port = self.address.trim_start_matches("http://");
        if connect(port, 80).await.is_err() {
            return Found::Nothing;
        }
        match self
            .json("GET", "/network", None, Duration::from_secs(5))
            .await
        {
            Ok(answer) => {
                let text = |key: &str| answer["me"][key].as_str().map(str::to_owned);
                match (text("name"), answer["groups"].is_array()) {
                    (Some(name), true) => Found::Network(Place {
                        name,
                        group: text("group").unwrap_or_default(),
                    }),
                    _ => Found::Nothing,
                }
            }
            Err(Problem::Named(name)) if name == "no_network" => Found::Alone,
            Err(_) => Found::Nothing,
        }
    }

    /// Like [`Self::find`], but remembers in the folder that there was a network. If Puffcube is
    /// gone for a moment, the server must not start with files that know nobody
    pub async fn find_again(&self, folder: &Path) -> Result<Found> {
        let memory = folder.join(MEMORY);
        let found = self.find().await;
        match &found {
            Found::Network(place) => {
                let line = format!(
                    "This server is {} in a network on Puffcube, where its permissions are.\n\
                     Delete this file if you moved the server to another place.\n",
                    place.name
                );
                if std::fs::read_to_string(&memory).ok().as_ref() != Some(&line) {
                    std::fs::write(&memory, line)
                        .map_err(|error| format!("cannot write {MEMORY}: {error}"))?;
                }
            }
            Found::Alone => drop(std::fs::remove_file(&memory)),
            Found::Nothing if memory.exists() => {
                return Err(format!(
                    "This server was in a network on Puffcube, but Puffcube does not answer. If \
                     you moved the server to another place, delete plugins/data/puffperms/{MEMORY}"
                ));
            }
            Found::Nothing => {}
        }
        Ok(found)
    }

    /// A value and its version. Before the first time, that is null and 0
    pub async fn load(&self, owner: &str, key: &str) -> Result<(Value, i64)> {
        let path = format!("/network/data/{owner}/{key}");
        match self.json("GET", &path, None, LIMIT).await {
            Ok(mut answer) => Ok((
                answer["value"].take(),
                answer["version"].as_i64().unwrap_or(0),
            )),
            Err(Problem::Named(name)) if name == "not_found" => Ok((Value::Null, 0)),
            Err(problem) => Err(problem.into()),
        }
    }

    /// Changes a value. If another server is faster, it starts again with what that one saved.
    /// `change` gives nothing back if there is nothing to do
    pub async fn change(
        &self,
        owner: &str,
        key: &str,
        change: impl Fn(Value) -> Option<Value>,
    ) -> Result<()> {
        let path = format!("/network/data/{owner}/{key}");
        for _ in 0..20 {
            let (old, version) = self.load(owner, key).await?;
            let Some(new) = change(old) else {
                return Ok(());
            };
            let body = json!({ "value": new, "version": version });
            match self.json("PUT", &path, Some(&body), LIMIT).await {
                Ok(_) => return Ok(()),
                Err(Problem::Named(name)) if name == "newer" => {}
                Err(Problem::Named(name)) if name == "too_big" => {
                    return Err(format!(
                        "{key} has more than 1 MB, which is too much for the data of a network. \
                         Use a database instead, see storage-method in config.yml"
                    ));
                }
                Err(problem) => return Err(problem.into()),
            }
        }
        Err(format!("other servers change {key} all the time"))
    }

    /// Deletes everything of an owner
    pub async fn delete(&self, owner: &str) -> Result<()> {
        let path = format!("/network/data/{owner}");
        match self.json("DELETE", &path, None, LIMIT).await {
            Err(Problem::Named(name)) if name == "not_found" => Ok(()),
            result => result.map(|_| ()).map_err(String::from),
        }
    }

    pub async fn send(&self, topic: &str, body: &Value) -> Result<()> {
        let message = json!({ "topic": topic, "body": body });
        self.json("POST", "/network/messages", Some(&message), LIMIT)
            .await
            .map(|_| ())
            .map_err(String::from)
    }

    /// Waits for messages of other servers. Gives the bodies for this topic, and where to go on
    pub async fn hear(&self, topic: &str, after: Option<i64>) -> Result<(Vec<Value>, i64)> {
        let path = after.map_or_else(
            || "/network/messages".to_owned(),
            |after| format!("/network/messages?after={after}"),
        );
        let answer = self
            .json("GET", &path, None, Duration::from_secs(40))
            .await?;
        let messages = answer["messages"].as_array().into_iter().flatten();
        let bodies = messages
            .filter(|message| message["topic"] == topic)
            .map(|message| message["body"].clone())
            .collect();
        let last = answer["last"].as_i64().or(after).unwrap_or(0);
        Ok((bodies, last))
    }
}
