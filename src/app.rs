//! The running plugin: settings, groups, tracks and players, and how changes are saved and shared.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::{AbortHandle, LocalBoxFuture, abortable};
use futures_util::lock::Mutex;
use futures_util::stream;
use serde_json::{Value, json};

use crate::commands::Kept;
use crate::core::action::{Action, CONSOLE_ID, CONSOLE_NAME, Target};
use crate::core::config::{Config, ContextsFile, DEFAULT_CONFIG};
use crate::core::context::ContextSet;
use crate::core::engine::{Cache, CachedData, CheckResult, Query, Subject, Tristate, World};
use crate::core::holder::{DEFAULT_GROUP, Group, Holder, Track, User};
use crate::core::node::HolderType;
use crate::core::text::Text;
use crate::core::time;
use crate::messages::{self, HolderName};
use crate::messaging::{Message, Messages};
use crate::net::{Result, sleep, spawn};
use crate::puffcube::{Found, Place, Puffcube};
use crate::storage::open::{Opener, Storage};
use crate::verbose::{self, Verbose};
use crate::web::Web;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The permission that lets somebody type `/lp` at all
pub const COMMAND_PERMISSION: &str = "puffperms:command";

/// Somebody who is on the server
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub id: String,
    pub name: String,
    /// Such as `en_us`
    pub locale: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

/// What the plugin needs from the Minecraft server. Tests have a small one of their own
pub trait Host {
    fn players(&self) -> Vec<Player>;
    /// World, dimension and game mode of somebody who is online
    fn contexts(&self, id: &str) -> ContextSet;
    /// All worlds, dimensions and game modes that there are
    fn possible_contexts(&self) -> ContextSet;
    fn is_op(&self, id: &str) -> bool;
    fn set_op(&self, id: &str, op: bool);
    fn tell(&self, id: &str, text: &Text);
    fn log(&self, level: Level, line: &str);
    /// Every permission that Puffkin and its plugins registered
    fn permissions(&self) -> Vec<String>;
    /// Sends the list of commands to everybody again
    fn refresh_commands(&self);
    /// Runs a command as a player
    fn run_command(&self, id: &str, command: &str) -> LocalBoxFuture<'static, ()>;
    fn server_version(&self) -> String;
}

/// Who typed a command
#[derive(Clone)]
pub struct Sender {
    /// None for the console
    pub id: Option<String>,
    pub name: String,
    pub reply: Rc<dyn Fn(&Text)>,
}

impl Sender {
    pub fn tell(&self, text: impl std::borrow::Borrow<Text>) {
        (self.reply)(text.borrow());
    }

    pub fn is_console(&self) -> bool {
        self.id.is_none()
    }

    pub fn id(&self) -> &str {
        self.id.as_deref().unwrap_or(CONSOLE_ID)
    }
}

/// What counts for a player right now
struct Current {
    until: u128,
    contexts: ContextSet,
    data: Rc<CachedData>,
}

struct Loaded {
    user: User,
    since: i64,
    current: Option<Current>,
}

#[derive(Default)]
struct State {
    groups: BTreeMap<String, Group>,
    tracks: BTreeMap<String, Track>,
    /// Everybody who is online, and those who are about to join
    users: HashMap<String, Loaded>,
    cache: Cache,
}

impl State {
    /// Everything has to be worked out again
    fn forget(&mut self) {
        self.cache.clear();
        for loaded in self.users.values_mut() {
            loaded.current = None;
        }
    }
}

/// Something that happens in the background, one after another
enum Job {
    Log(Action),
    Push(Message),
}

pub struct App {
    pub host: Rc<dyn Host>,
    pub folder: PathBuf,
    pub found: Found,
    pub storage: Storage,
    pub messages: Option<Messages>,
    pub web: Web,
    pub verbose: Verbose,
    pub kept: Kept,
    pub started: i64,
    /// Commands run one after another
    pub commands: Mutex<()>,
    config: RefCell<Rc<Config>>,
    contexts: RefCell<ContextsFile>,
    state: RefCell<State>,
    /// Counts what was saved, so that nothing old gets into the memory
    writes: Cell<u64>,
    jobs: RefCell<VecDeque<Job>>,
    working: Cell<bool>,
    refresh_waits: Cell<bool>,
    update_waits: Cell<bool>,
    sync_waits: Cell<bool>,
    stopped: Cell<bool>,
    /// Somebody can use other commands than those they see
    commands_changed: Cell<bool>,
    /// What runs until the server stops
    tasks: RefCell<Vec<AbortHandle>>,
    /// Permissions that somebody asked for
    asked: RefCell<BTreeSet<String>>,
    /// When players typed their last command
    typed: RefCell<HashMap<String, u128>>,
}

/// So long contexts of a player are not asked for again
const CONTEXTS_MILLIS: u128 = 50;
const REFRESH_DELAY: Duration = Duration::from_millis(500);
const SYNC_DELAY: Duration = Duration::from_millis(500);
const UPDATE_DELAY: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_secs(3);
/// Users who did not join stay in the memory for so many seconds
const KEEP_SECONDS: i64 = 60;
const MAX_ASKED: usize = 10_000;

/// Reads a file, and creates it if there is none
fn read_or_create(path: &std::path::Path, default: &str) -> Result<String> {
    let name = path.display();
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => std::fs::write(path, default)
            .map(|()| default.to_owned())
            .map_err(|error| format!("cannot write {name}: {error}")),
        Err(error) => Err(format!("cannot read {name}: {error}")),
    }
}

impl App {
    fn read_files(folder: &std::path::Path) -> Result<(Config, ContextsFile)> {
        let config = read_or_create(&folder.join("config.yml"), DEFAULT_CONFIG)?;
        let config = Config::parse(&config).map_err(|error| format!("config.yml: {error}"))?;
        let contexts = read_or_create(&folder.join("contexts.json"), ContextsFile::DEFAULT)?;
        let contexts =
            ContextsFile::parse(&contexts).map_err(|error| format!("contexts.json: {error}"))?;
        Ok((config, contexts))
    }

    /// Reads the settings, opens the storage and loads the groups
    pub async fn start(
        host: Rc<dyn Host>,
        folder: PathBuf,
        puffcube: Puffcube,
    ) -> Result<Rc<Self>> {
        let (config, contexts) = Self::read_files(&folder)?;
        let found = puffcube.find_again(&folder).await?;
        let opener = Opener {
            config: &config,
            folder: &folder,
            puffcube: &puffcube,
            place: match &found {
                Found::Network(place) => Some(place),
                _ => None,
            },
        };
        let storage = opener.storage().await?;
        let messages = match opener.messages(&storage) {
            Ok(way) => way.map(Messages::new),
            Err(error) => {
                host.log(Level::Warn, &error);
                None
            }
        };
        let app = Rc::new(Self {
            web: Web::new(&config, &puffcube, &found),
            verbose: Verbose::default(),
            kept: Kept::default(),
            host,
            folder,
            found,
            storage,
            messages,
            started: time::now(),
            commands: Mutex::default(),
            config: RefCell::new(Rc::new(config)),
            contexts: RefCell::new(contexts),
            state: RefCell::default(),
            writes: Cell::default(),
            jobs: RefCell::default(),
            working: Cell::default(),
            refresh_waits: Cell::default(),
            update_waits: Cell::default(),
            sync_waits: Cell::default(),
            stopped: Cell::default(),
            commands_changed: Cell::default(),
            tasks: RefCell::default(),
            asked: RefCell::default(),
            typed: RefCell::default(),
        });
        app.sync().await?;
        app.run_background();
        Ok(app)
    }

    /// Runs something next to everything else, but not longer than the server
    pub fn run(&self, task: impl Future<Output = ()> + 'static) {
        let (task, handle) = abortable(task);
        let mut tasks = self.tasks.borrow_mut();
        tasks.retain(|task| !task.is_aborted());
        tasks.push(handle.clone());
        spawn(async move {
            let _ = task.await;
            // It is over, so nobody has to remember it
            handle.abort();
        });
    }

    /// Finishes what is still to do before the server stops
    pub async fn stop(self: &Rc<Self>) {
        self.stopped.set(true);
        self.kept.editor.close().await;
        if self.update_waits.replace(false) {
            self.jobs.borrow_mut().push_back(Job::Push(Message::Update));
        }
        self.work().await;
        // Something else is still at it
        for _ in 0..100 {
            if !self.working.get() {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
        for task in self.tasks.borrow_mut().drain(..) {
            task.abort();
        }
    }

    fn run_background(self: &Rc<Self>) {
        let app = self.clone();
        self.run(async move {
            let mut synced = time::now();
            loop {
                sleep(TICK).await;
                app.tick(&mut synced).await;
            }
        });
        if self.messages.is_some() {
            let app = self.clone();
            self.run(async move {
                if let Some(messages) = &app.messages {
                    messages
                        .listen(
                            |message| app.hear(message),
                            |problem| match problem {
                                Some(error) => app.warn(&format!(
                                    "Cannot hear the other servers, trying again: {error}"
                                )),
                                None => {
                                    app.host.log(Level::Info, "Hearing the other servers again")
                                }
                            },
                        )
                        .await;
                }
            });
        }
    }

    async fn tick(self: &Rc<Self>, synced: &mut i64) {
        self.remove_expired().await;
        self.unload_absent();
        if self.commands_changed.take() {
            self.refresh_soon();
        }
        let config = self.config();
        let minutes = i64::try_from(config.sync_minutes).unwrap_or(0);
        if minutes > 0 && time::now() - *synced >= minutes * 60 {
            *synced = time::now();
            self.sync_soon();
        }
        if config.watch_files && self.storage.changed_outside() {
            self.sync_soon();
        }
    }

    pub fn warn(&self, line: &str) {
        self.host.log(Level::Warn, line);
    }

    pub fn config(&self) -> Rc<Config> {
        self.config.borrow().clone()
    }

    /// Reads `config.yml` and `contexts.json` again
    pub fn reload_config(self: &Rc<Self>) -> Result<()> {
        let (config, contexts) = Self::read_files(&self.folder)?;
        *self.config.borrow_mut() = Rc::new(config);
        *self.contexts.borrow_mut() = contexts;
        self.state.borrow_mut().forget();
        self.refresh_soon();
        Ok(())
    }

    // ---- What there is ----------------------------------------------------------------------

    pub fn with_world<T>(&self, task: impl FnOnce(World<'_>) -> T) -> T {
        let config = self.config();
        let state = self.state.borrow();
        task(World {
            config: &config,
            groups: &state.groups,
            tracks: &state.tracks,
        })
    }

    pub fn group(&self, name: &str) -> Option<Group> {
        self.state.borrow().groups.get(name).cloned()
    }

    /// Finds a group by its name or its display name
    pub fn find_group(&self, name: &str) -> Option<Group> {
        self.with_world(|world| world.find_group(name).cloned())
    }

    pub fn groups(&self) -> Vec<Group> {
        self.state.borrow().groups.values().cloned().collect()
    }

    pub fn track(&self, name: &str) -> Option<Track> {
        self.state.borrow().tracks.get(name).cloned()
    }

    pub fn tracks(&self) -> Vec<Track> {
        self.state.borrow().tracks.values().cloned().collect()
    }

    /// Users who are online, or were a moment ago
    pub fn loaded_users(&self) -> Vec<User> {
        let state = self.state.borrow();
        state.users.values().map(|it| it.user.clone()).collect()
    }

    pub fn loaded_user(&self, id: &str) -> Option<User> {
        let state = self.state.borrow();
        state.users.get(id).map(|loaded| loaded.user.clone())
    }

    pub fn online(&self, name_or_id: &str) -> Option<Player> {
        self.host
            .players()
            .into_iter()
            .find(|player| player.id == name_or_id || player.name.eq_ignore_ascii_case(name_or_id))
    }

    pub fn group_name(&self, group: &Group) -> HolderName {
        HolderName {
            kind: HolderType::Group,
            id: group.name.clone(),
            display: self.with_world(|world| world.display_name(group)),
        }
    }

    pub fn user_name(user: &User) -> HolderName {
        HolderName {
            kind: HolderType::User,
            id: user.id.clone(),
            display: user.username.clone(),
        }
    }

    /// The name of this server, if it has one of its own
    pub fn server_name(&self) -> Option<String> {
        let config = self.config();
        match (&config.server, &self.found) {
            (Some(name), _) => Some(name.clone()).filter(|name| name != "global"),
            (None, Found::Network(place)) => Some(place.name.clone()),
            _ => None,
        }
    }

    /// Contexts that everybody on this server has
    pub fn static_contexts(&self) -> ContextSet {
        let mut out = self.contexts.borrow().fixed.clone();
        let config = self.config();
        match (&config.server, &self.found) {
            (Some(name), _) => out.add("server", name),
            (None, Found::Network(place)) => out.add("server", Place::server_context(place)),
            _ => {}
        }
        out
    }

    /// Contexts of commands that name none
    pub fn default_contexts(&self) -> ContextSet {
        self.contexts.borrow().default.clone()
    }

    /// The contexts of somebody who is online
    pub fn contexts_of(&self, id: &str) -> ContextSet {
        let config = self.config();
        let mut out = self.static_contexts();
        for (key, value) in self.host.contexts(id).iter() {
            if config.disabled_contexts.contains(key) {
                continue;
            }
            out.add(key, value);
            if key == "world" {
                let mut value = value;
                while let Some(other) = config.world_rewrite.get(value)
                    && !out.contains("world", other)
                {
                    out.add("world", other);
                    value = other;
                }
            }
        }
        out
    }

    /// Contexts that somebody can choose from
    pub fn possible_contexts(&self) -> ContextSet {
        let mut out = self.host.possible_contexts();
        out.merge(&self.static_contexts());
        let state = self.state.borrow();
        let groups = state.groups.values().map(|group| &group.nodes);
        let users = state.users.values().map(|loaded| &loaded.user.nodes);
        for node in groups.chain(users).flat_map(|nodes| nodes.iter()) {
            out.merge(&node.contexts);
        }
        let config = self.config();
        for key in &config.disabled_contexts {
            out.remove_key(key);
        }
        out
    }

    /// Permissions that exist, as far as anybody knows
    pub fn known_permissions(&self) -> BTreeSet<String> {
        let mut out = self.asked.borrow().clone();
        out.extend(self.host.permissions());
        let state = self.state.borrow();
        let groups = state.groups.values().map(|group| &group.nodes);
        let users = state.users.values().map(|loaded| &loaded.user.nodes);
        for node in groups.chain(users).flat_map(|nodes| nodes.iter()) {
            if node.is_permission() && !node.is_wildcard() && !node.key().contains(['{', '(']) {
                out.insert(node.key().to_owned());
            }
        }
        out.extend(crate::commands::all_permissions());
        out
    }

    // ---- What somebody may do -----------------------------------------------------------------

    /// Contexts and permissions that count for a player right now
    pub fn current(&self, id: &str) -> Option<(ContextSet, Rc<CachedData>)> {
        let now = time::millis();
        if let Some(current) = &self.state.borrow().users.get(id)?.current
            && now < current.until
        {
            return Some((current.contexts.clone(), current.data.clone()));
        }
        let contexts = self.contexts_of(id);
        let query = Query::contextual(contexts.clone());
        let config = self.config();
        let mut state = self.state.borrow_mut();
        let State {
            groups,
            tracks,
            users,
            cache,
        } = &mut *state;
        let loaded = users.get_mut(id)?;
        let world = World {
            config: &config,
            groups,
            tracks,
        };
        let data = cache.get(world, Subject::User(&loaded.user), &query);
        if let Some(before) = &loaded.current
            && !Rc::ptr_eq(&before.data, &data)
            && before.data.permissions != data.permissions
        {
            self.commands_changed.set(true);
        }
        loaded.current = Some(Current {
            until: now + CONTEXTS_MILLIS,
            contexts: contexts.clone(),
            data: data.clone(),
        });
        Some((contexts, data))
    }

    /// Works something out for any user or group
    pub fn data(&self, subject: Subject<'_>, query: &Query) -> CachedData {
        self.with_world(|world| world.calculate(subject, query))
    }

    pub fn check(&self, id: &str, permission: &str) -> CheckResult {
        self.remember_asked(permission);
        self.current(id)
            .map(|(_, data)| data.check(permission))
            .unwrap_or_default()
    }

    fn remember_asked(&self, permission: &str) {
        let mut asked = self.asked.borrow_mut();
        if asked.len() < MAX_ASKED && !asked.contains(permission) {
            asked.insert(permission.to_owned());
        }
    }

    /// The answer to Puffkin, or nothing if it has to decide by itself
    pub fn answer(self: &Rc<Self>, id: &str, permission: &str) -> Option<bool> {
        if permission == COMMAND_PERMISSION {
            return Some(self.may_use_commands(id));
        }
        let result = self.check(id, permission);
        self.record_check(verbose::PUFFKIN, id, permission, &result);
        match result.result {
            Tristate::True => Some(true),
            Tristate::False => Some(false),
            Tristate::Undefined => None,
        }
    }

    /// For `/lp verbose`
    pub fn record_check(
        self: &Rc<Self>,
        origin: &'static str,
        id: &str,
        permission: &str,
        result: &CheckResult,
    ) {
        if self.verbose.is_on() {
            let what = verbose::What::Permission(permission.to_owned(), result.clone());
            self.record(origin, id, what);
        }
    }

    pub fn record(self: &Rc<Self>, origin: &'static str, id: &str, what: verbose::What) {
        let state = self.state.borrow();
        let name = state.users.get(id).and_then(|it| it.user.username.clone());
        drop(state);
        self.verbose.offer(verbose::Event {
            origin,
            name: name.unwrap_or_else(|| id.to_owned()),
            id: id.to_owned(),
            contexts: self.current(id).map(|it| it.0).unwrap_or_default(),
            time: time::millis(),
            what,
        });
    }

    fn may_use_commands(&self, id: &str) -> bool {
        crate::commands::permissions()
            .iter()
            .any(|permission| self.player_may(id, permission))
    }

    fn player_value(&self, id: &str, permission: &str) -> Tristate {
        match self.check(id, permission).result {
            Tristate::Undefined if self.config().commands_allow_op && self.host.is_op(id) => {
                Tristate::True
            }
            result => result,
        }
    }

    fn player_may(&self, id: &str, permission: &str) -> bool {
        self.player_value(id, permission).as_bool()
    }

    /// What somebody has for one of the `luckperms.…` permissions. Operators have all of them
    pub fn value(self: &Rc<Self>, sender: &Sender, permission: &str) -> Tristate {
        match &sender.id {
            Some(id) => {
                let result = self.check(id, permission);
                self.record_check(verbose::PUFFPERMS, id, permission, &result);
                self.player_value(id, permission)
            }
            None => Tristate::True,
        }
    }

    pub fn may(self: &Rc<Self>, sender: &Sender, permission: &str) -> bool {
        self.value(sender, permission).as_bool()
    }

    /// Remembers when a player typed a command. False if the last one was a moment ago
    pub fn count_command(&self, id: &str, now: u128, pause: u128) -> bool {
        let mut typed = self.typed.borrow_mut();
        typed.retain(|_, at| now < *at + pause);
        if typed.contains_key(id) {
            return false;
        }
        typed.insert(id.to_owned(), now);
        true
    }

    // ---- Players ------------------------------------------------------------------------------

    /// Reads a user as it is saved
    pub async fn load_user(&self, id: &str) -> Result<User> {
        let user = self.storage.users.load_user(id).await?;
        let mut user = user.unwrap_or_else(|| User::new(id));
        if user.username.is_none() {
            user.username = self.storage.names.player_name(id).await?;
        }
        // Databases only have the name in small letters
        if let Some(name) = self.loaded_user(id).and_then(|loaded| loaded.username)
            && let Some(stored) = &mut user.username
            && stored.eq_ignore_ascii_case(&name)
        {
            *stored = name;
        }
        Ok(user)
    }

    /// Loads somebody who is about to join
    pub async fn login(self: &Rc<Self>, id: &str, name: &str) -> Result<()> {
        loop {
            let writes = self.writes.get();
            let before = self.load_user(id).await?;
            let mut user = before.clone();
            user.username = Some(name.to_owned());
            tidy(&mut user);
            if writes != self.writes.get() {
                continue;
            }
            self.state.borrow_mut().users.insert(
                id.to_owned(),
                Loaded {
                    user: user.clone(),
                    since: time::now(),
                    current: None,
                },
            );
            self.state.borrow_mut().cache.forget(&user.id());
            if before.username.as_deref() != Some(name) {
                self.storage.names.save_player(id, name).await?;
                if !before.is_default() {
                    self.storage.users.save_user(&before, &user).await?;
                }
            }
            return Ok(());
        }
    }

    /// The player is on the server now
    pub fn joined(self: &Rc<Self>, id: &str) {
        self.apply_op(id);
    }

    /// World or game mode of a player are different now
    pub fn moved(self: &Rc<Self>, id: &str) {
        if let Some(loaded) = self.state.borrow_mut().users.get_mut(id)
            && let Some(current) = &mut loaded.current
        {
            current.until = 0;
        }
        self.current(id);
        if self.commands_changed.take() {
            self.refresh_soon();
        }
    }

    /// Forgets those who are gone
    fn unload_absent(&self) {
        let online: BTreeSet<String> = self.host.players().into_iter().map(|p| p.id).collect();
        let now = time::now();
        let mut state = self.state.borrow_mut();
        let gone: Vec<String> = state
            .users
            .iter()
            .filter(|(id, loaded)| !online.contains(*id) && now - loaded.since > KEEP_SECONDS)
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            if let Some(loaded) = state.users.remove(&id) {
                state.cache.forget(&loaded.user.id());
            }
        }
    }

    /// `auto-op` and `enable-ops`
    fn apply_op(&self, id: &str) {
        let config = self.config();
        let wanted = if config.auto_op {
            self.check(id, "luckperms.autoop").result.as_bool()
        } else if config.enable_ops {
            return;
        } else {
            false
        };
        if self.host.is_op(id) != wanted {
            self.host.set_op(id, wanted);
        }
    }

    // ---- Saving -------------------------------------------------------------------------------

    /// Saves what changed and tells the other servers
    pub async fn save_user(self: &Rc<Self>, before: &User, after: &User) -> Result<()> {
        self.storage.users.save_user(before, after).await?;
        self.writes.set(self.writes.get() + 1);
        {
            let mut state = self.state.borrow_mut();
            if let Some(loaded) = state.users.get_mut(&after.id) {
                let (removed, added) = before.nodes.changes_to(&after.nodes);
                loaded.user.nodes.apply(&removed, &added);
                loaded.user.primary_group.clone_from(&after.primary_group);
                loaded.current = None;
            }
            state.cache.forget(&after.id());
        }
        self.refresh_soon();
        self.push(Message::User(after.id.clone()));
        Ok(())
    }

    /// `before` is `Group::default()` for a new one
    pub async fn save_group(self: &Rc<Self>, before: &Group, after: &Group) -> Result<()> {
        self.storage.groups.save_group(before, after).await?;
        self.writes.set(self.writes.get() + 1);
        {
            let mut state = self.state.borrow_mut();
            let (removed, added) = before.nodes.changes_to(&after.nodes);
            state
                .groups
                .entry(after.name.clone())
                .or_insert_with(|| Group::new(&after.name))
                .nodes
                .apply(&removed, &added);
        }
        self.changed();
        Ok(())
    }

    pub async fn delete_group(self: &Rc<Self>, name: &str) -> Result<()> {
        self.storage.groups.delete_group(name).await?;
        self.writes.set(self.writes.get() + 1);
        self.state.borrow_mut().groups.remove(name);
        self.changed();
        Ok(())
    }

    pub async fn save_track(self: &Rc<Self>, track: &Track) -> Result<()> {
        self.storage.tracks.save_track(track).await?;
        self.writes.set(self.writes.get() + 1);
        self.state
            .borrow_mut()
            .tracks
            .insert(track.name.clone(), track.clone());
        self.changed();
        Ok(())
    }

    pub async fn delete_track(self: &Rc<Self>, name: &str) -> Result<()> {
        self.storage.tracks.delete_track(name).await?;
        self.writes.set(self.writes.get() + 1);
        self.state.borrow_mut().tracks.remove(name);
        self.changed();
        Ok(())
    }

    /// Something changed that counts for more than one user
    fn changed(self: &Rc<Self>) {
        self.state.borrow_mut().forget();
        self.refresh_soon();
        if self.messages.is_none()
            || !self.config().auto_push_updates
            || self.update_waits.replace(true)
        {
            return;
        }
        let app = self.clone();
        spawn(async move {
            sleep(UPDATE_DELAY).await;
            if app.update_waits.replace(false) {
                app.job(Job::Push(Message::Update));
            }
        });
    }

    /// Takes away what is over
    async fn remove_expired(self: &Rc<Self>) {
        let now = time::now();
        for before in self.groups() {
            let mut group = before.clone();
            if group.remove_expired(now)
                && let Err(error) = self.save_group(&before, &group).await
            {
                self.warn(&format!("Cannot save the group {}: {error}", group.name));
            }
        }
        for before in self.loaded_users() {
            let mut user = before.clone();
            if tidy(&mut user)
                && let Err(error) = self.save_user(&before, &user).await
            {
                self.warn(&format!("Cannot save {}: {error}", user.display_name()));
            }
        }
    }

    /// Reads groups, tracks and online users again
    pub async fn sync(self: &Rc<Self>) -> Result<()> {
        loop {
            let writes = self.writes.get();
            let groups = self.storage.groups.load_groups().await?;
            let tracks = self.storage.tracks.load_tracks().await?;
            let ids: Vec<String> = self.state.borrow().users.keys().cloned().collect();
            let users: Vec<Result<User>> = stream::iter(ids)
                .map(|id| async move { self.load_user(&id).await })
                .buffer_unordered(8)
                .collect()
                .await;
            let users: Vec<User> = users.into_iter().collect::<Result<_>>()?;
            if writes != self.writes.get() {
                continue;
            }
            let mut state = self.state.borrow_mut();
            state.groups = groups
                .into_iter()
                .map(|group| (group.name.clone(), group))
                .collect();
            state.tracks = tracks
                .into_iter()
                .map(|track| (track.name.clone(), track))
                .collect();
            for user in users {
                Self::put(&mut state, user);
            }
            state.forget();
            break;
        }
        if self.group(DEFAULT_GROUP).is_none() {
            self.save_group(&Group::default(), &Group::new(DEFAULT_GROUP))
                .await?;
        }
        self.refresh_soon();
        Ok(())
    }

    /// Replaces a user in the memory, but only if there is one
    fn put(state: &mut State, mut user: User) {
        tidy(&mut user);
        if let Some(loaded) = state.users.get_mut(&user.id) {
            if user.username.is_none() {
                user.username = loaded.user.username.take();
            }
            loaded.user = user;
            loaded.current = None;
        }
    }

    /// Reads groups and tracks again if other servers can change them, too
    pub async fn refresh_groups(self: &Rc<Self>) -> Result<()> {
        let shared = self.storage.groups.is_shared() || self.storage.tracks.is_shared();
        if !shared {
            return Ok(());
        }
        let writes = self.writes.get();
        let groups = self.storage.groups.load_groups().await?;
        let tracks = self.storage.tracks.load_tracks().await?;
        if writes != self.writes.get() {
            return Ok(());
        }
        let groups = groups.into_iter().map(|it| (it.name.clone(), it)).collect();
        let tracks = tracks.into_iter().map(|it| (it.name.clone(), it)).collect();
        let mut state = self.state.borrow_mut();
        if state.groups != groups || state.tracks != tracks {
            state.groups = groups;
            state.tracks = tracks;
            state.forget();
            drop(state);
            self.refresh_soon();
        }
        Ok(())
    }

    async fn sync_user(self: &Rc<Self>, id: &str) {
        loop {
            if !self.state.borrow().users.contains_key(id) {
                return;
            }
            let writes = self.writes.get();
            match self.load_user(id).await {
                Ok(_) if writes != self.writes.get() => {}
                Ok(user) => {
                    let mut state = self.state.borrow_mut();
                    state.cache.forget(&user.id());
                    Self::put(&mut state, user);
                    drop(state);
                    return self.refresh_soon();
                }
                Err(error) => return self.warn(&format!("Cannot read a user again: {error}")),
            }
        }
    }

    pub fn sync_soon(self: &Rc<Self>) {
        if self.sync_waits.replace(true) {
            return;
        }
        let app = self.clone();
        spawn(async move {
            sleep(SYNC_DELAY).await;
            app.sync_waits.set(false);
            if let Err(error) = app.sync().await {
                app.warn(&format!("Cannot read everything again: {error}"));
            }
        });
    }

    /// Players see other commands after a change
    fn refresh_soon(self: &Rc<Self>) {
        if self.refresh_waits.replace(true) {
            return;
        }
        let app = self.clone();
        spawn(async move {
            sleep(REFRESH_DELAY).await;
            app.refresh_waits.set(false);
            let players = app.host.players();
            for player in &players {
                app.apply_op(&player.id);
            }
            if app.config().update_client_command_list && !players.is_empty() {
                app.host.refresh_commands();
            }
        });
    }

    // ---- Log and messages ---------------------------------------------------------------------

    fn job(self: &Rc<Self>, job: Job) {
        self.jobs.borrow_mut().push_back(job);
        let app = self.clone();
        spawn(async move { app.work().await });
    }

    async fn work(&self) {
        if self.working.replace(true) {
            return;
        }
        while let Some(job) = self.next_job() {
            let result = match job {
                Job::Log(action) => self.storage.log.log(&action).await,
                Job::Push(message) => self.send(&message).await,
            };
            if let Err(error) = result {
                self.warn(&error);
            }
        }
        self.working.set(false);
    }

    fn next_job(&self) -> Option<Job> {
        self.jobs.borrow_mut().pop_front()
    }

    async fn send(&self, message: &Message) -> Result<()> {
        match &self.messages {
            Some(messages) => messages
                .send(message)
                .await
                .map_err(|error| format!("Cannot tell the other servers: {error}")),
            None => Ok(()),
        }
    }

    fn push(self: &Rc<Self>, message: Message) {
        if self.messages.is_some() && self.config().auto_push_updates {
            self.job(Job::Push(message));
        }
    }

    /// Tells all other servers to read everything again
    pub async fn push_update(&self) -> Result<()> {
        self.send(&Message::Update).await
    }

    /// Such as `Bob@bedwars-1`
    pub fn name_and_place(&self, sender: &Sender) -> String {
        let name = if sender.is_console() {
            CONSOLE_NAME
        } else {
            &sender.name
        };
        match self.server_name() {
            Some(server) => format!("{name}@{server}"),
            None => name.to_owned(),
        }
    }

    /// Who puts something on the website
    pub fn uploader(&self, sender: &Sender) -> Value {
        json!({ "name": self.name_and_place(sender), "uuid": sender.id() })
    }

    /// Writes down who did what, and tells those who want to know
    pub fn log(self: &Rc<Self>, sender: &Sender, target: Target, description: String) {
        let name = self.name_and_place(sender);
        let action = Action::new(sender.id(), &name, target, description);
        self.notify(&action, sender.id.as_deref());
        if self.messages.is_some() && self.config().push_log_entries {
            self.job(Job::Push(Message::Log(Box::new(action.clone()))));
        }
        self.job(Job::Log(action));
    }

    fn notify(&self, action: &Action, except: Option<&str>) {
        let config = self.config();
        let hidden = config.log_notify_filtered.iter().any(|filter| {
            fancy_regex::Regex::new(&format!("^(?:{filter})$"))
                .is_ok_and(|regex| regex.is_match(&action.description).unwrap_or(false))
        });
        if !config.log_notify || hidden {
            return;
        }
        let line = messages::log(action);
        for player in self.host.players() {
            if Some(player.id.as_str()) != except
                && self.player_may(&player.id, "luckperms.log.notify")
                && !self.ignores_log(&player.id)
            {
                self.host.tell(&player.id, &line);
            }
        }
    }

    /// Whether a player turned messages about the log off
    pub fn ignores_log(&self, id: &str) -> bool {
        let state = self.state.borrow();
        state.users.get(id).is_some_and(|loaded| {
            loaded
                .user
                .nodes
                .iter()
                .any(|node| node.key() == IGNORE_LOG_NODE && node.value && node.contexts.is_empty())
        })
    }

    fn hear(self: &Rc<Self>, message: Message) {
        match message {
            Message::Update => self.sync_soon(),
            Message::User(id) => {
                let app = self.clone();
                spawn(async move { app.sync_user(&id).await });
            }
            Message::Log(action) => {
                if self.config().broadcast_received_log_entries {
                    self.notify(&action, None);
                }
            }
            Message::Custom { .. } => {}
        }
    }
}

pub const IGNORE_LOG_NODE: &str = "luckperms.log.notify.ignoring";

/// Takes away what is over, and makes sure that the user is in a group. Says whether something
/// changed
pub fn tidy(user: &mut User) -> bool {
    let expired = user.remove_expired(time::now());
    user.give_default_if_needed() || expired
}
