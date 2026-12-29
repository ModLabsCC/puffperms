//! Where users, groups, tracks and the log are saved.

pub mod bson;
pub mod document;
pub mod file;
pub mod mongo;
pub mod mysql;
pub mod open;
pub mod puffcube;
pub mod sql;

use std::rc::Rc;

use crate::core::action::{Action, Filter};
use crate::core::holder::{Group, Track, User};
use crate::net::Result;

/// One of the ways to save everything
pub enum Backend {
    File(file::FileStore),
    Puffcube(puffcube::PuffcubeStore),
    Sql(Rc<sql::SqlStore>),
    Mongo(mongo::MongoStore),
}

macro_rules! each {
    ($self:ident, $store:ident => $call:expr) => {
        match $self {
            Backend::File($store) => $call,
            Backend::Puffcube($store) => $call.await,
            Backend::Sql($store) => $call.await,
            Backend::Mongo($store) => $call.await,
        }
    };
}

impl Backend {
    pub fn name(&self) -> &str {
        match self {
            Self::File(store) => store.name(),
            Self::Puffcube(_) => "Puffcube",
            Self::Sql(store) => store.name(),
            Self::Mongo(_) => "MongoDB",
        }
    }

    /// Whether several servers can use it at the same time
    pub fn is_shared(&self) -> bool {
        !matches!(self, Self::File(_))
    }

    /// Nothing if there is nothing about this user
    pub async fn load_user(&self, id: &str) -> Result<Option<User>> {
        each!(self, store => store.load_user(id))
    }

    /// Saves what changed between `before` and `after`, and keeps what other servers changed
    pub async fn save_user(&self, before: &User, after: &User) -> Result<()> {
        each!(self, store => store.save_user(before, after))
    }

    /// Everybody who has more than the group `default`
    pub async fn all_users(&self) -> Result<Vec<User>> {
        each!(self, store => store.all_users())
    }

    pub async fn load_groups(&self) -> Result<Vec<Group>> {
        each!(self, store => store.load_groups())
    }

    /// `before` is empty for a new group
    pub async fn save_group(&self, before: &Group, after: &Group) -> Result<()> {
        each!(self, store => store.save_group(before, after))
    }

    pub async fn delete_group(&self, name: &str) -> Result<()> {
        each!(self, store => store.delete_group(name))
    }

    pub async fn load_tracks(&self) -> Result<Vec<Track>> {
        each!(self, store => store.load_tracks())
    }

    pub async fn save_track(&self, track: &Track) -> Result<()> {
        each!(self, store => store.save_track(track))
    }

    pub async fn delete_track(&self, name: &str) -> Result<()> {
        each!(self, store => store.delete_track(name))
    }

    /// Remembers which name belongs to which UUID
    pub async fn save_player(&self, id: &str, name: &str) -> Result<()> {
        each!(self, store => store.save_player(id, name))
    }

    pub async fn player_id(&self, name: &str) -> Result<Option<String>> {
        each!(self, store => store.player_id(name))
    }

    pub async fn player_name(&self, id: &str) -> Result<Option<String>> {
        each!(self, store => store.player_name(id))
    }

    pub async fn delete_player(&self, id: &str) -> Result<()> {
        each!(self, store => store.delete_player(id))
    }

    pub async fn log(&self, action: &Action) -> Result<()> {
        each!(self, store => store.log(action))
    }

    /// The newest lines first, and how many there are
    pub async fn log_page(
        &self,
        filter: &Filter,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Action>, usize)> {
        each!(self, store => store.log_page(filter, offset, limit))
    }

    pub async fn ping(&self) -> Result<()> {
        each!(self, store => store.ping())
    }
}

/// Cuts a page out of a log whose oldest line comes first
fn page(
    actions: Vec<Action>,
    filter: &Filter,
    offset: usize,
    limit: usize,
) -> (Vec<Action>, usize) {
    let mut found: Vec<Action> = actions
        .into_iter()
        .filter(|action| filter.takes(action))
        .collect();
    found.reverse();
    let total = found.len();
    (found.into_iter().skip(offset).take(limit).collect(), total)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::core::action::{CONSOLE_ID, CONSOLE_NAME, Target};
    use crate::core::context::ContextSet;
    use crate::core::holder::Holder;
    use crate::core::node::{ChatMetaType, Node};

    pub const BOB: &str = "c1d60c50-70b5-4722-8057-87767557e50d";
    const EVE: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";

    /// Runs a test that needs timers and connections
    pub fn run(task: impl Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let limit = std::time::Duration::from_secs(60);
        let task = async { tokio::time::timeout(limit, task).await };
        let result = tokio::task::LocalSet::new().block_on(&runtime, task);
        assert!(result.is_ok(), "this test hangs");
    }

    /// What every storage has to be able to do. It has to be empty
    pub async fn check(store: &Backend) {
        store.ping().await.unwrap();
        assert_eq!(store.load_user(BOB).await.unwrap(), None);
        assert!(store.load_groups().await.unwrap().is_empty());

        // Nodes of every kind come back as they were
        let context = ContextSet::from_iter([("server", "a"), ("server", "b"), ("x", "y")]);
        let world = ContextSet::default().with("world", "the nether");
        let mut admin = Group::new("admin");
        for node in [
            Node::new("some.permission"),
            Node::new("other.permission")
                .value(false)
                .contexts(context.clone()),
            Node::new("weight.100"),
            Node::new("displayname.The 'Boss'; -- \\"),
            Node::parent("default").contexts(world.clone()),
            Node::parent("gone").value(false),
            Node::chat_meta(ChatMetaType::Prefix, 100, "&c[Ädmin.] ☃😀 \"quoted\""),
            Node::chat_meta(ChatMetaType::Suffix, -5, "").value(false),
            Node::meta("max.homes", "5.5").expiry(Some(4_000_000_000)),
            Node::new("r=a\\.(b|c)"),
        ] {
            admin.set_node(node);
        }
        store.save_group(&Group::default(), &admin).await.unwrap();
        store
            .save_group(&Group::default(), &Group::new("default"))
            .await
            .unwrap();
        let groups = store.load_groups().await.unwrap();
        assert_eq!(groups.len(), 2);
        let loaded = groups.iter().find(|group| group.name == "admin").unwrap();
        assert_eq!(*loaded, admin);

        // Two servers change the same group, and nothing gets lost
        let (mut here, mut there) = (admin.clone(), admin.clone());
        here.set_node(Node::new("from.here"));
        there.set_node(Node::new("from.there"));
        there.unset_node(&Node::new("some.permission"));
        store.save_group(&admin, &here).await.unwrap();
        store.save_group(&admin, &there).await.unwrap();
        let groups = store.load_groups().await.unwrap();
        let both = groups.iter().find(|group| group.name == "admin").unwrap();
        assert!(both.nodes.iter().any(|node| node.key() == "from.here"));
        assert!(both.nodes.iter().any(|node| node.key() == "from.there"));
        assert!(
            !both
                .nodes
                .iter()
                .any(|node| node.key() == "some.permission")
        );
        store.delete_group("admin").await.unwrap();
        assert_eq!(store.load_groups().await.unwrap().len(), 1);

        // Users
        store.save_player(BOB, "Bob").await.unwrap();
        let before = User::new(BOB);
        let mut bob = before.clone();
        bob.username = Some("Bob".into());
        bob.set_node(Node::parent("admin"));
        bob.set_node(Node::parent("mod").contexts(world));
        bob.set_node(Node::new("fly").expiry(Some(4_000_000_000)));
        bob.set_primary_group("admin");
        store.save_user(&before, &bob).await.unwrap();
        let loaded = store.load_user(BOB).await.unwrap().unwrap();
        assert_eq!(loaded.nodes, bob.nodes);
        assert_eq!(loaded.stored_primary_group(), "admin");
        assert!(loaded.username.unwrap().eq_ignore_ascii_case("bob"));
        let everybody = store.all_users().await.unwrap();
        assert_eq!(everybody.len(), 1);
        assert_eq!(everybody[0].nodes, bob.nodes);
        let mut plain = User::new(BOB);
        plain.username = Some("Bob".into());
        store.save_user(&bob, &plain).await.unwrap();
        assert!(store.all_users().await.unwrap().is_empty());

        // Names
        assert_eq!(store.player_id("bOb").await.unwrap().as_deref(), Some(BOB));
        let name = store.player_name(BOB).await.unwrap().unwrap();
        assert!(name.eq_ignore_ascii_case("bob"));
        store.save_player(BOB, ".New Name").await.unwrap();
        store.save_player(EVE, "Bob").await.unwrap();
        assert_eq!(store.player_id("bob").await.unwrap().as_deref(), Some(EVE));
        let id = store.player_id(".new name").await.unwrap();
        assert_eq!(id.as_deref(), Some(BOB));
        store.delete_player(EVE).await.unwrap();
        assert_eq!(store.player_id("bob").await.unwrap(), None);
        assert_eq!(store.player_id("nobody").await.unwrap(), None);

        // Tracks
        let mut track = Track {
            name: "staff".into(),
            groups: vec!["default".into(), "mod".into()],
        };
        store.save_track(&track).await.unwrap();
        track.groups.push("admin".into());
        store.save_track(&track).await.unwrap();
        assert_eq!(store.load_tracks().await.unwrap(), [track]);
        store.delete_track("staff").await.unwrap();
        assert!(store.load_tracks().await.unwrap().is_empty());

        // The log
        for number in 0..5 {
            let target = if number == 3 {
                Target::user(BOB, Some("Bob"))
            } else {
                Target::group("admin")
            };
            let what = format!("permission set some.{number} 'true'");
            let action = Action::new(CONSOLE_ID, CONSOLE_NAME, target, what);
            store.log(&action).await.unwrap();
        }
        let (lines, total) = store.log_page(&Filter::default(), 1, 2).await.unwrap();
        assert_eq!(total, 5);
        assert_eq!(lines[0].description, "permission set some.3 'true'");
        assert_eq!(lines[0].target.id.as_deref(), Some(BOB));
        assert_eq!(lines[1].target.id, None);
        assert_eq!(lines[1].source_name, CONSOLE_NAME);
        let filter = Filter {
            user: Some(BOB.into()),
            search: Some("SOME".into()),
            ..Filter::default()
        };
        assert_eq!(store.log_page(&filter, 0, 9).await.unwrap().1, 1);
    }
}
