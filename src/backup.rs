//! `/lp export` and `/lp import`, with the files of LuckPerms.

use std::rc::Rc;

use futures_util::StreamExt;
use futures_util::stream;
use serde_json::{Map, Value, json};

use crate::app::{App, tidy};
use crate::core::holder::{DEFAULT_GROUP, Group, Holder, Track, User};
use crate::core::node::{Node, valid_group_name};
use crate::core::random::parse_uuid;
use crate::core::time;
use crate::net::Result;

/// So many users are read or written at the same time
const AT_ONCE: usize = 8;

/// Collects everything. `say` gets to know what happens
pub async fn export(
    app: &Rc<App>,
    who: &str,
    users: bool,
    groups: bool,
    say: impl Fn(&str),
) -> Result<Value> {
    let mut out = Map::new();
    out.insert(
        "metadata".to_owned(),
        json!({ "generatedBy": who, "generatedAt": time::for_web(time::now()) }),
    );
    let nodes = |nodes: &mut dyn Iterator<Item = &Node>| -> Value {
        nodes.map(Node::to_json).collect::<Vec<_>>().into()
    };
    if groups {
        say("Gathering group data...");
        let mut list: Vec<(i32, Group)> = app
            .groups()
            .into_iter()
            .map(|group| (app.with_world(|world| world.weight(&group)), group))
            .map(|(weight, group)| (weight.unwrap_or(0), group))
            .collect();
        list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let list = list.iter().map(|(_, group)| {
            let nodes = nodes(&mut group.nodes.iter());
            (group.name.clone(), json!({ "nodes": nodes }))
        });
        out.insert("groups".to_owned(), Value::Object(list.collect()));
        say("Gathering track data...");
        let tracks = app.tracks().into_iter();
        let tracks = tracks.map(|track| (track.name, json!({ "groups": track.groups })));
        out.insert("tracks".to_owned(), Value::Object(tracks.collect()));
    }
    if users {
        say("Gathering user data...");
        let mut users = app.storage.users.all_users().await?;
        say(&format!("Found {} unique users to export.", users.len()));
        users.sort_by(|a, b| a.id.cmp(&b.id));
        let mut list = Map::new();
        for user in users {
            let mut json = Map::new();
            if let Some(name) = &user.username {
                json.insert("username".to_owned(), name.as_str().into());
            }
            if user.stored_primary_group() != DEFAULT_GROUP {
                json.insert(
                    "primaryGroup".to_owned(),
                    user.stored_primary_group().into(),
                );
            }
            json.insert("nodes".to_owned(), nodes(&mut user.nodes.iter()));
            list.insert(user.id, Value::Object(json));
        }
        out.insert("users".to_owned(), Value::Object(list));
    }
    Ok(Value::Object(out))
}

struct ImportedUser {
    id: String,
    username: Option<String>,
    primary_group: Option<String>,
    nodes: Vec<Node>,
}

/// What a file has
#[derive(Default)]
pub struct Import {
    groups: Vec<(String, Vec<Node>)>,
    tracks: Vec<Track>,
    users: Vec<ImportedUser>,
}

fn track(name: &str, groups: &Value) -> Track {
    let groups = groups.as_array().into_iter().flatten();
    Track {
        name: name.to_lowercase(),
        groups: groups
            .filter_map(Value::as_str)
            .map(str::to_lowercase)
            .collect(),
    }
}

impl Import {
    /// Whether this came from the web editor and not from an export
    pub fn is_from_editor(data: &Value) -> bool {
        data.get("knownPermissions").is_some()
    }

    pub fn read(data: &Value) -> Self {
        let mut out = Self::default();
        let word = |value: &Value| value.as_str().map(str::to_owned);
        if Self::is_from_editor(data) {
            for holder in data["permissionHolders"].as_array().into_iter().flatten() {
                let id = holder["id"].as_str().unwrap_or_default();
                let nodes = Node::list_from_json(&holder["nodes"]);
                if holder["type"] == "group" {
                    out.groups.push((id.to_lowercase(), nodes));
                } else if let Some(id) = parse_uuid(id) {
                    let name = word(&holder["displayName"]);
                    out.users.push(ImportedUser {
                        id,
                        username: name.filter(|name| parse_uuid(name).is_none()),
                        primary_group: None,
                        nodes,
                    });
                }
            }
            for value in data["tracks"].as_array().into_iter().flatten() {
                let name = value["id"].as_str().unwrap_or_default();
                out.tracks.push(track(name, &value["groups"]));
            }
        } else {
            let section = |key: &str| data[key].as_object().into_iter().flatten();
            for (name, group) in section("groups") {
                let nodes = Node::list_from_json(&group["nodes"]);
                out.groups.push((name.to_lowercase(), nodes));
            }
            for (name, value) in section("tracks") {
                out.tracks.push(track(name, &value["groups"]));
            }
            for (id, user) in section("users") {
                if let Some(id) = parse_uuid(id) {
                    out.users.push(ImportedUser {
                        id,
                        username: word(&user["username"]),
                        primary_group: word(&user["primaryGroup"]),
                        nodes: Node::list_from_json(&user["nodes"]),
                    });
                }
            }
        }
        out.groups.retain(|(name, _)| valid_group_name(name));
        out.tracks.retain(|track| valid_group_name(&track.name));
        out
    }

    pub fn total(&self) -> usize {
        self.groups.len() + self.tracks.len() + self.users.len()
    }

    /// Saves everything. With `merge`, what is there stays. `progress` gets to know how many are done
    pub async fn run(self, app: &Rc<App>, merge: bool, progress: impl Fn(usize)) -> Result<()> {
        let mut done = 0;
        for (name, nodes) in self.groups {
            let known = app.group(&name);
            let mut group = known.clone().unwrap_or_else(|| Group::new(&name));
            put(&mut group, nodes, merge);
            let before = known.unwrap_or_default();
            app.storage.groups.save_group(&before, &group).await?;
            done += 1;
            progress(done);
        }
        for track in self.tracks {
            app.storage.tracks.save_track(&track).await?;
            done += 1;
            progress(done);
        }
        let mut users = stream::iter(self.users)
            .map(|user| user.save(app, merge))
            .buffer_unordered(AT_ONCE);
        while let Some(result) = users.next().await {
            result?;
            done += 1;
            progress(done);
        }
        app.sync().await?;
        if app.messages.is_some() && app.config().auto_push_updates {
            app.push_update().await?;
        }
        Ok(())
    }
}

fn put(holder: &mut impl Holder, nodes: Vec<Node>, merge: bool) {
    if merge {
        nodes
            .into_iter()
            .for_each(|node| holder.nodes_mut().add(node));
    } else {
        holder.nodes_mut().replace(nodes);
    }
}

impl ImportedUser {
    async fn save(self, app: &Rc<App>, merge: bool) -> Result<()> {
        let before: User = app.load_user(&self.id).await?;
        let mut user = before.clone();
        put(&mut user, self.nodes, merge);
        if let Some(group) = self.primary_group {
            user.set_primary_group(&group);
        }
        tidy(&mut user);
        if user.username.is_none()
            && let Some(name) = self.username
        {
            app.storage.names.save_player(&self.id, &name).await?;
            user.username = Some(name);
        }
        app.storage.users.save_user(&before, &user).await
    }
}
