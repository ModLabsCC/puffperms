//! The data that every network on Puffcube keeps for its servers.
//!
//! | Owner | Key | What |
//! | --- | --- | --- |
//! | `puffperms` | `groups`, `tracks` | All of them |
//! | `puffperms` | `users-0` to `users-f` | The UUIDs that have more than the group `default` |
//! | `puffperms` | `log`, `log-0` to `log-49` | The log, 100 lines each |
//! | a UUID | `puffperms` | What this player has, so it goes away with the player |
//! | `name:NAME` | `puffperms` | The UUID of this name |

use std::collections::BTreeMap;

use futures_util::StreamExt;
use futures_util::stream::iter;
use serde_json::{Map, Value, json};

use super::document::{self, Style};
use super::page;
use crate::core::action::{Action, Filter};
use crate::core::holder::{Group, Track, User};
use crate::net::Result;
use crate::puffcube::Puffcube;

pub const OWNER: &str = "puffperms";
const KEY: &str = "puffperms";
const LOG_PAGES: i64 = 50;
const LOG_LINES: usize = 100;
/// How many questions at once
const PARALLEL: usize = 12;

pub struct PuffcubeStore {
    api: Puffcube,
}

/// A name as an owner: letters, digits, `_`, `-`, `:` and dots, up to 64 of them
fn name_owner(name: &str) -> String {
    let mut out = "name:".to_owned();
    for byte in name.to_lowercase().bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!(".{byte:02x}"));
        }
    }
    if out.len() > 64 {
        use sha2::Digest as _;
        let hash = sha2::Sha256::digest(name.to_lowercase().as_bytes());
        out = format!("name:.{}", crate::core::random::hex(&hash[..24]));
    }
    out
}

/// Which of the 16 lists has this user
fn shard(id: &str) -> String {
    let first = id.chars().next().filter(char::is_ascii_hexdigit);
    format!("users-{}", first.unwrap_or('0'))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn strings(value: &Value) -> Vec<String> {
    let values = value.as_array().into_iter().flatten();
    values
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect()
}

impl PuffcubeStore {
    pub fn new(api: Puffcube) -> Self {
        Self { api }
    }

    async fn change_map(&self, key: &str, change: impl Fn(&mut Map<String, Value>)) -> Result<()> {
        let change = |old: Value| {
            let old = object(old);
            let mut new = old.clone();
            change(&mut new);
            (new != old).then(|| Value::Object(new))
        };
        self.api.change(OWNER, key, change).await
    }

    pub async fn load_user(&self, id: &str) -> Result<Option<User>> {
        let (document, _) = self.api.load(id, KEY).await?;
        Ok((!document.is_null()).then(|| document::read_user(id, &document)))
    }

    pub async fn save_user(&self, before: &User, after: &User) -> Result<()> {
        let (removed, added) = before.nodes.changes_to(&after.nodes);
        let is_default = std::cell::Cell::new(false);
        let change = |old: Value| {
            let mut user = after.clone();
            if !old.is_null() {
                let current = document::read_user(&after.id, &old);
                user.nodes = current.nodes;
                user.nodes.apply(&removed, &added);
                user.username = after.username.clone().or(current.username);
            }
            is_default.set(user.is_default());
            let new = document::write_user(&user, Style::Plain, false);
            (new != old).then_some(new)
        };
        self.api.change(&after.id, KEY, change).await?;
        let is_default = is_default.get();
        let change = |old: Value| {
            let mut ids = strings(&old);
            let known = ids.contains(&after.id);
            if is_default == !known {
                return None;
            }
            if is_default {
                ids.retain(|id| *id != after.id);
            } else {
                ids.push(after.id.clone());
            }
            Some(json!(ids))
        };
        self.api.change(OWNER, &shard(&after.id), change).await
    }

    pub async fn all_users(&self) -> Result<Vec<User>> {
        let lists: Vec<Result<(Value, i64)>> = iter("0123456789abcdef".chars())
            .map(|first| async move { self.api.load(OWNER, &format!("users-{first}")).await })
            .buffered(PARALLEL)
            .collect()
            .await;
        let mut ids = Vec::new();
        for list in lists {
            ids.extend(strings(&list?.0));
        }
        let users: Vec<Result<Option<User>>> = iter(ids)
            .map(|id| async move { self.load_user(&id).await })
            .buffered(PARALLEL)
            .collect()
            .await;
        let mut out = Vec::new();
        for user in users {
            // Somebody who was deleted can still be on the list
            out.extend(user?.filter(|user| !user.is_default()));
        }
        Ok(out)
    }

    async fn load_map(&self, key: &str) -> Result<BTreeMap<String, Value>> {
        let (value, _) = self.api.load(OWNER, key).await?;
        Ok(object(value).into_iter().collect())
    }

    pub async fn load_groups(&self) -> Result<Vec<Group>> {
        let groups = self.load_map("groups").await?;
        Ok(groups
            .iter()
            .map(|(name, document)| document::read_group(name, document))
            .collect())
    }

    pub async fn save_group(&self, before: &Group, after: &Group) -> Result<()> {
        let (removed, added) = before.nodes.changes_to(&after.nodes);
        let change = |all: &mut Map<String, Value>| {
            let mut group = after.clone();
            if let Some(current) = all.get(&after.name) {
                group.nodes = document::read_nodes(current);
                group.nodes.apply(&removed, &added);
            }
            all.insert(
                group.name.clone(),
                document::write_group(&group, Style::Plain, false),
            );
        };
        self.change_map("groups", change).await
    }

    pub async fn delete_group(&self, name: &str) -> Result<()> {
        self.change_map("groups", |all| drop(all.shift_remove(name)))
            .await
    }

    pub async fn load_tracks(&self) -> Result<Vec<Track>> {
        let tracks = self.load_map("tracks").await?;
        Ok(tracks
            .iter()
            .map(|(name, document)| document::read_track(name, document))
            .collect())
    }

    pub async fn save_track(&self, track: &Track) -> Result<()> {
        let change = |all: &mut Map<String, Value>| {
            all.insert(track.name.clone(), document::write_track(track, false));
        };
        self.change_map("tracks", change).await
    }

    pub async fn delete_track(&self, name: &str) -> Result<()> {
        self.change_map("tracks", |all| drop(all.shift_remove(name)))
            .await
    }

    pub async fn save_player(&self, id: &str, name: &str) -> Result<()> {
        let old_name = self.player_name(id).await?;
        let owner = name_owner(name);
        if let Some(old) = old_name.filter(|old| name_owner(old) != owner) {
            // Only if nobody else got the old name in the meantime
            if self.player_id(&old).await?.as_deref() == Some(id) {
                self.api.delete(&name_owner(&old)).await?;
            }
        }
        let change = |old: Value| {
            let mut user = document::read_user(id, &old);
            user.username = Some(name.to_owned());
            let new = document::write_user(&user, Style::Plain, false);
            (new != old).then_some(new)
        };
        self.api.change(id, KEY, change).await?;
        let change = |old: Value| (old != id).then(|| json!(id));
        self.api.change(&owner, KEY, change).await
    }

    pub async fn player_id(&self, name: &str) -> Result<Option<String>> {
        let (id, _) = self.api.load(&name_owner(name), KEY).await?;
        Ok(id.as_str().map(str::to_owned))
    }

    pub async fn player_name(&self, id: &str) -> Result<Option<String>> {
        Ok(self.load_user(id).await?.and_then(|user| user.username))
    }

    pub async fn delete_player(&self, id: &str) -> Result<()> {
        if let Some(name) = self.player_name(id).await?
            && self.player_id(&name).await?.as_deref() == Some(id)
        {
            self.api.delete(&name_owner(&name)).await?;
        }
        let change = |old: Value| {
            let mut user = document::read_user(id, &old);
            user.username.take()?;
            Some(if user.is_default() {
                Value::Null
            } else {
                document::write_user(&user, Style::Plain, false)
            })
        };
        self.api.change(id, KEY, change).await
    }

    pub async fn log(&self, action: &Action) -> Result<()> {
        let (page, _) = self.api.load(OWNER, "log").await?;
        let mut page = page.as_i64().unwrap_or(0);
        for _ in 0..5 {
            let full = std::cell::Cell::new(false);
            let change = |old: Value| {
                // An old page with this number is written over
                let mut lines = if old["page"] == page {
                    old["lines"].as_array().cloned().unwrap_or_default()
                } else {
                    Vec::new()
                };
                full.set(lines.len() >= LOG_LINES);
                if full.get() {
                    return None;
                }
                lines.push(action.to_json());
                Some(json!({ "page": page, "lines": lines }))
            };
            let key = format!("log-{}", page % LOG_PAGES);
            self.api.change(OWNER, &key, change).await?;
            if !full.get() {
                return Ok(());
            }
            page += 1;
            let change = |old: Value| (old.as_i64().unwrap_or(0) < page).then(|| json!(page));
            self.api.change(OWNER, "log", change).await?;
        }
        Err("the log is full".into())
    }

    pub async fn log_page(
        &self,
        filter: &Filter,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Action>, usize)> {
        let (last, _) = self.api.load(OWNER, "log").await?;
        let last = last.as_i64().unwrap_or(0);
        let pages: Vec<Result<(Value, i64)>> = iter((last - LOG_PAGES + 1).max(0)..=last)
            .map(|page| async move {
                let key = format!("log-{}", page % LOG_PAGES);
                self.api.load(OWNER, &key).await
            })
            .buffered(PARALLEL)
            .collect()
            .await;
        let mut actions = Vec::new();
        for page in pages {
            let page = page?.0;
            let lines = page["lines"].as_array().into_iter().flatten();
            actions.extend(lines.filter_map(Action::from_json));
        }
        Ok(page(actions, filter, offset, limit))
    }

    pub async fn ping(&self) -> Result<()> {
        self.api.load(OWNER, "log").await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Backend;
    use super::super::tests::{check, run};
    use super::*;
    use crate::core::action::{CONSOLE_ID, CONSOLE_NAME, Target};
    use crate::testing;

    #[test]
    fn the_data_of_a_network_keeps_everything() {
        run(async {
            let api = testing::fake_puffcube().await;
            check(&Backend::Puffcube(PuffcubeStore::new(api))).await;
        });
    }

    #[test]
    fn a_long_log_goes_on_with_a_new_page() {
        run(async {
            let store = PuffcubeStore::new(testing::fake_puffcube().await);
            for number in 0..205 {
                let what = format!("line {number}");
                let action = Action::new(CONSOLE_ID, CONSOLE_NAME, Target::group("a"), what);
                store.log(&action).await.unwrap();
            }
            let (lines, total) = store.log_page(&Filter::default(), 0, 1).await.unwrap();
            assert_eq!((total, lines[0].description.as_str()), (205, "line 204"));
        });
    }

    #[test]
    fn names_fit_into_an_address() {
        assert_eq!(name_owner("Bob_1"), "name:bob_1");
        assert_eq!(name_owner(".A b"), "name:.2ea.20b");
        assert!(name_owner(&"ö".repeat(16)).len() <= 64);
        assert_ne!(name_owner("a.2e"), name_owner("a."));
    }
}
