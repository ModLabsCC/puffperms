//! `/lp`: finds the right command, checks permissions, and shows the help.

#![allow(
    clippy::result_large_err,
    reason = "it is the answer to a command, and there are not many of them"
)]

mod args;
mod bulk;
mod editor;
mod group;
mod holder;
mod log;
mod misc;
mod spec;
#[cfg(test)]
mod tests;
mod track;
mod user;
#[cfg(test)]
mod web_tests;

use std::rc::Rc;
use std::time::Duration;

use crate::app::{App, Sender, tidy};
use crate::core::action::{Target, TargetKind, Word, describe};
use crate::core::config::Config;
use crate::core::context::ContextSet;
use crate::core::engine::{Query, Subject, Tristate};
use crate::core::holder::{Group, Holder, HolderId, NodeMap, Track, User};
use crate::core::node::{MAX_NAME_LENGTH, Node};
use crate::core::random::parse_uuid;
use crate::core::text::{AQUA, DARK_GREEN, Text, empty, text};
use crate::core::time;
use crate::messages::{self as m, HolderName};
use crate::net::{sleep, spawn};

use args::{Args, is_name, is_quote, replace_short, split};
use spec::{Command, MAIN, Slot};
pub use spec::{all_permissions, permissions};

/// Why a command ends early
pub enum Stop {
    /// This is wrong
    Say(Text),
    /// The arguments are wrong, so show the help
    Usage,
    /// The storage or the network does not work. The first part is for the console
    Failed(String, Text),
}

impl From<Text> for Stop {
    fn from(text: Text) -> Self {
        Self::Say(text)
    }
}

/// What commands remember for later ones
#[derive(Default)]
pub struct Kept {
    pub editor: editor::Store,
    pub bulk: bulk::Waiting,
}

pub type Outcome = Result<(), Stop>;

/// A command while it runs
pub struct Call<'a> {
    pub app: &'a Rc<App>,
    pub sender: &'a Sender,
    pub label: &'a str,
    /// Such as `luckperms.user.permission.set`
    pub permission: String,
    pub args: Args,
}

/// The user or group that a command changes
#[derive(Clone, Debug)]
pub enum Owner {
    User(User),
    Group(Group),
}

impl Holder for Owner {
    fn id(&self) -> HolderId {
        match self {
            Self::User(user) => user.id(),
            Self::Group(group) => group.id(),
        }
    }

    fn nodes(&self) -> &NodeMap {
        match self {
            Self::User(user) => &user.nodes,
            Self::Group(group) => &group.nodes,
        }
    }

    fn nodes_mut(&mut self) -> &mut NodeMap {
        match self {
            Self::User(user) => &mut user.nodes,
            Self::Group(group) => &mut group.nodes,
        }
    }
}

impl Owner {
    pub fn subject(&self) -> Subject<'_> {
        match self {
            Self::User(user) => Subject::User(user),
            Self::Group(group) => Subject::Group(group),
        }
    }

    /// Users are always in a group
    pub fn give_default(&mut self) {
        if let Self::User(user) = self {
            user.give_default_if_needed();
        }
    }

    pub fn target(&self) -> Target {
        match self {
            Self::User(user) => Target::user(&user.id, user.username.as_deref()),
            Self::Group(group) => Target::group(&group.name),
        }
    }
}

/// A user or a group as it is saved, and as it will be
pub struct Edit<T> {
    pub before: T,
    pub now: T,
}

impl<T: Clone> Edit<T> {
    pub fn new(before: T) -> Self {
        Self {
            now: before.clone(),
            before,
        }
    }
}

impl Call<'_> {
    pub fn tell(&self, text: impl std::borrow::Borrow<Text>) {
        self.sender.tell(text);
    }

    pub fn config(&self) -> Rc<Config> {
        self.app.config()
    }

    // ---- Exact permissions, if config.yml asks for them -----------------------------------------

    fn allowed(condition: bool) -> Outcome {
        if condition {
            Ok(())
        } else {
            Err(m::command_no_permission().into())
        }
    }

    /// Whether the sender may `modify` or `view` this user, group or track
    pub fn may_touch(&self, how: &str, kind: TargetKind, name: &str) -> bool {
        if !self.config().argument_based_command_permissions {
            return true;
        }
        let name = match kind {
            TargetKind::User if self.sender.id.as_deref() == Some(name) => "self",
            TargetKind::User => "others",
            _ => name,
        };
        let kind = kind.name().to_lowercase();
        let own = format!("{}.{how}.{name}", self.permission);
        let global = format!("luckperms.{how}.{kind}.{name}");
        self.exact(&own, &global).as_bool()
    }

    fn exact(&self, own: &str, global: &str) -> Tristate {
        match self.app.value(self.sender, own) {
            Tristate::Undefined => self.app.value(self.sender, global),
            value => value,
        }
    }

    pub fn modify(&self, holder: &impl Holder) -> Outcome {
        let id = holder.id();
        Self::allowed(self.may_touch("modify", id.kind().into(), id.name()))
    }

    pub fn view(&self, holder: &impl Holder) -> Outcome {
        let id = holder.id();
        Self::allowed(self.may_touch("view", id.kind().into(), id.name()))
    }

    pub fn modify_track(&self, track: &Track) -> Outcome {
        Self::allowed(self.may_touch("modify", TargetKind::Track, &track.name))
    }

    pub fn view_track(&self, track: &Track) -> Outcome {
        Self::allowed(self.may_touch("view", TargetKind::Track, &track.name))
    }

    /// Whether the sender may change something in these contexts
    pub fn check_contexts(&self, contexts: &ContextSet) -> Outcome {
        if !self.config().argument_based_command_permissions {
            return Ok(());
        }
        let value = |context: &str| {
            let own = format!("{}.usecontext.{context}", self.permission);
            self.exact(&own, &format!("luckperms.usecontext.{context}"))
        };
        Self::allowed(if contexts.is_empty() {
            value("global").as_bool()
        } else {
            contexts
                .iter()
                .all(|(k, v)| value(&format!("{k}.{v}")) != Tristate::False)
        })
    }

    pub fn may_use(&self, arguments: &[&str]) -> bool {
        !self.config().argument_based_command_permissions
            || self.app.may(
                self.sender,
                &format!("{}.{}", self.permission, arguments.join(".")),
            )
    }

    pub fn check_arguments(&self, arguments: &[&str]) -> Outcome {
        Self::allowed(self.may_use(arguments))
    }

    /// `require-sender-group-membership-to-modify`: whether the sender is in the group
    pub fn is_member(&self, group: &str, contexts: &ContextSet) -> bool {
        let Some(id) = &self.sender.id else {
            return true;
        };
        if !self.config().require_sender_group_membership {
            return true;
        }
        self.app.loaded_user(id).is_some_and(|user| {
            let query = Query::contextual(contexts.clone());
            let data = self.app.data(Subject::User(&user), &query);
            let result = data.check(&format!("group.{group}"));
            result.result.as_bool() && result.processor == Some("common.DirectProcessor")
        })
    }

    pub fn check_member(&self, group: &str, contexts: &ContextSet) -> Outcome {
        Self::allowed(self.is_member(group, contexts))
    }

    /// The same for whoever is changed, which only counts if that is a group
    pub fn check_owner(&self, owner: &impl Holder, contexts: &ContextSet) -> Outcome {
        match owner.id() {
            HolderId::Group(name) => self.check_member(&name, contexts),
            HolderId::User(_) => Ok(()),
        }
    }

    // ---- Users, groups and tracks ---------------------------------------------------------------

    pub fn name(&self, owner: &Owner) -> HolderName {
        match owner {
            Owner::User(user) => App::user_name(user),
            Owner::Group(group) => self.app.group_name(group),
        }
    }

    /// Finds the UUID of a player by name. It does not matter whether they are online
    pub async fn user_id(&self, input: &str) -> Result<String, Stop> {
        if let Some(id) = parse_uuid(input) {
            return Ok(id);
        }
        if let Some(player) = self.app.online(input) {
            return Ok(player.id);
        }
        let known = self.app.storage.names.player_id(input).await;
        if let Some(id) = known.map_err(|error| Stop::Failed(error, m::user_load_error()))? {
            return Ok(id);
        }
        // Names of players on Bedrock start with a dot and can have spaces
        let usual = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ' ');
        let valid = !input.is_empty()
            && input.chars().count() <= MAX_NAME_LENGTH
            && (self.config().allow_invalid_usernames || input.chars().all(usual));
        Err(Stop::Say(if valid {
            m::user_not_found(input)
        } else {
            m::user_invalid_entry(input)
        }))
    }

    pub async fn load_user(&self, id: &str) -> Result<User, Stop> {
        let user = self.app.load_user(id).await;
        user.map_err(|error| Stop::Failed(error, m::user_load_error()))
    }

    /// Finds a group by its name or display name
    pub fn find_group(&self, name: &str) -> Result<Group, Stop> {
        self.app
            .find_group(name)
            .ok_or_else(|| m::group_not_found(name).into())
    }

    pub fn find_track(&self, name: &str) -> Result<Track, Stop> {
        let name = name.to_lowercase();
        if !is_name(&name) {
            return Err(m::track_invalid_entry(&name).into());
        }
        self.app
            .track(&name)
            .ok_or_else(|| m::track_not_found(&name).into())
    }

    /// A track that has at least two groups
    pub fn find_long_track(&self, name: &str) -> Result<Track, Stop> {
        let track = self.find_track(name)?;
        if track.groups.len() <= 1 {
            return Err(m::track_empty(&track.name).into());
        }
        Ok(track)
    }

    pub async fn save(&self, edit: &Edit<Owner>) -> Outcome {
        match (&edit.before, &edit.now) {
            (Owner::User(before), Owner::User(now)) => self.save_user(before, now).await,
            (Owner::Group(before), Owner::Group(now)) => self.save_group(before, now).await,
            _ => Ok(()),
        }
    }

    pub async fn save_user(&self, before: &User, now: &User) -> Outcome {
        let result = self.app.save_user(before, now).await;
        result.map_err(|error| Stop::Failed(error, m::user_save_error(&App::user_name(now))))
    }

    pub async fn save_group(&self, before: &Group, now: &Group) -> Outcome {
        let result = self.app.save_group(before, now).await;
        result.map_err(|error| Stop::Failed(error, m::group_save_error(&self.app.group_name(now))))
    }

    pub async fn save_track(&self, track: &Track) -> Outcome {
        let result = self.app.save_track(track).await;
        result.map_err(|error| Stop::Failed(error, m::track_save_error(&track.name)))
    }

    /// Writes a line into the log
    pub fn log<'a>(&self, target: Target, words: impl IntoIterator<Item = Word<'a>>) {
        self.app.log(self.sender, target, describe(words));
    }

    /// Saves, tells the sender and writes into the log
    pub async fn finish<'a>(
        &self,
        edit: &Edit<Owner>,
        said: Text,
        words: impl IntoIterator<Item = Word<'a>>,
    ) -> Outcome {
        self.save(edit).await?;
        self.tell(said);
        self.log(edit.now.target(), words);
        Ok(())
    }

    /// Checks what is new for a node that somebody typed
    pub fn check_node(&self, node: &Node, contexts: &ContextSet) -> Outcome {
        if let Some(group) = node.group_name() {
            self.check_member(group, contexts)?;
        }
        Ok(())
    }

    /// Whether `/lp` needs the word `global` to mean every context
    pub fn undo(&self) -> m::Undo<'_> {
        m::Undo {
            label: self.label,
            explicit_global: !self.app.default_contexts().is_empty(),
        }
    }
}

/// A page of a list, its number and how many there are. A wrong number means the first page
pub fn page_of<T>(items: &[T], page: usize, size: usize) -> (&[T], usize, usize) {
    let pages = items.len().div_ceil(size).max(1);
    let page = if (1..=pages).contains(&page) { page } else { 1 };
    let start = (page - 1) * size;
    let end = (start + size).min(items.len());
    (&items[start..end], page, pages)
}

fn running() -> Text {
    m::prefixed(
        empty()
            .color(DARK_GREEN)
            .append(text("Running "))
            .append(text("puffperms").color(AQUA))
            .append(text(" "))
            .append(text(format!("v{}", crate::app::VERSION)).color(AQUA))
            .append(text(".")),
    )
}

/// Commands that change nothing, which also work with `commands-read-only-mode`
fn only_reads(permission: &str) -> bool {
    let name = permission.trim_start_matches("luckperms.");
    let last = name.rsplit('.').next().unwrap_or(name);
    name.starts_with("log.")
        || matches!(
            last,
            "sync"
                | "info"
                | "editor"
                | "verbose"
                | "tree"
                | "search"
                | "export"
                | "reloadconfig"
                | "translations"
                | "listgroups"
                | "listtracks"
                | "check"
                | "showtracks"
                | "listmembers"
        )
}

fn is_disabled(config: &Config, sender: &Sender) -> bool {
    if sender.is_console() {
        config.disable_commands_console
    } else {
        config.disable_commands_players
    }
}

/// Whether somebody may use a command
pub fn is_authorized(app: &Rc<App>, sender: &Sender, permission: &str) -> bool {
    let config = app.config();
    let read_only = if sender.is_console() {
        config.read_only_console
    } else {
        config.read_only_players
    };
    (!read_only || only_reads(permission)) && app.may(sender, permission)
}

fn may_any(app: &Rc<App>, sender: &Sender, command: &Command, scope: &str) -> bool {
    command
        .permissions(scope)
        .iter()
        .any(|permission| is_authorized(app, sender, permission))
}

/// The milliseconds between two commands of a player
const RATE_LIMIT: u128 = 500;
const SLOW: Duration = Duration::from_secs(10);

/// Runs what somebody typed after `/lp`
pub async fn run(app: &Rc<App>, sender: &Sender, label: &str, input: &str) {
    let config = app.config();
    if let Some(id) = &sender.id
        && config.commands_rate_limit
        && !app.count_command(id, time::millis(), RATE_LIMIT)
    {
        app.warn(&format!(
            "{} is spamming commands of puffperms, so this one does nothing",
            sender.name
        ));
        return;
    }
    if is_disabled(&config, sender) {
        return sender.tell(m::commands_disabled());
    }
    let guard = match app.commands.try_lock() {
        Some(guard) => guard,
        None => {
            sender.tell(m::already_executing_command());
            app.commands.lock().await
        }
    };
    let done = Rc::new(std::cell::Cell::new(false));
    let (watch, watched, line) = (app.clone(), done.clone(), input.to_owned());
    spawn(async move {
        sleep(SLOW).await;
        if !watched.get() {
            watch.warn(&format!("/lp {line} still runs after 10 seconds"));
        }
    });
    execute(app, sender, label, input).await;
    done.set(true);
    drop(guard);
}

async fn execute(app: &Rc<App>, sender: &Sender, label: &str, input: &str) {
    let mut words = split(input, false);
    replace_short(&mut words, true);
    let Some(first) = words.first().filter(|word| !word.trim().is_empty()) else {
        return welcome(app, sender, label);
    };
    let main = Command::find(MAIN, first).filter(|main| may_any(app, sender, main, &main.scope()));
    let Some(main) = main else {
        sender.tell(running());
        for main in MAIN {
            if main.is_shown() && may_any(app, sender, main, &main.scope()) {
                sender.tell(main.main_line(label));
            }
        }
        return;
    };
    let found = match find(app, sender, label, main, &words) {
        Ok(found) => found,
        Err(lines) => return lines.iter().for_each(|line| sender.tell(line)),
    };
    let mut call = Call {
        app,
        sender,
        label,
        permission: found.command.permission(&found.scope),
        args: Args::new(found.args),
    };
    let result = dispatch(&mut call, main, &found).await;
    match result {
        Ok(()) => {}
        Err(Stop::Say(text)) => sender.tell(text),
        Err(Stop::Usage) => found
            .command
            .details()
            .iter()
            .for_each(|line| sender.tell(line)),
        Err(Stop::Failed(error, text)) => {
            app.warn(&format!("/{label} {input}: {error}"));
            sender.tell(text);
        }
    }
}

fn welcome(app: &Rc<App>, sender: &Sender, label: &str) {
    sender.tell(running());
    let may = MAIN
        .iter()
        .any(|main| main.is_shown() && may_any(app, sender, main, &main.scope()));
    if may {
        return sender.tell(m::view_available_commands_prompt(label));
    }
    let groups = app.groups();
    if groups.len() <= 1 && groups.iter().all(|group| group.nodes.is_empty()) {
        sender.tell(m::first_time_setup(label, &sender.name));
    } else {
        sender.tell(m::no_permission_for_subcommands());
    }
}

/// The command at the end of what was typed
struct Found<'a> {
    command: &'static Command,
    /// `permission`, `parent` or `meta`, if the command is below one of them
    above: &'static str,
    /// Such as `user.`
    scope: String,
    target: Option<&'a String>,
    args: &'a [String],
}

/// Follows the words to a command. If something is wrong, gives what to say
fn find<'a>(
    app: &Rc<App>,
    sender: &Sender,
    label: &str,
    main: &'static Command,
    words: &'a [String],
) -> Result<Found<'a>, Vec<Text>> {
    let scope = main.scope();
    let mut found = Found {
        command: main,
        above: "",
        scope: scope.clone(),
        target: None,
        args: &words[1..],
    };
    let mut usage = main.usage(label);
    if main.has_target() {
        found.target = found.args.first();
        found.args = found.args.get(1..).unwrap_or_default();
    }
    while !found.command.children.is_empty() {
        let may = |command: &Command| may_any(app, sender, command, &scope);
        let Some((word, rest)) = found.args.split_first() else {
            return Err(found
                .command
                .list(&usage, may)
                .unwrap_or_else(|| vec![m::command_no_permission()]));
        };
        let child = Command::find(found.command.children, word)
            .ok_or_else(|| vec![m::command_not_recognised()])?;
        if !may(child) {
            return Err(vec![m::command_no_permission()]);
        }
        if !child.children.is_empty() {
            found.above = child.name;
            usage = format!("{usage} {}", child.name);
        }
        found.command = child;
        found.args = rest;
    }
    if !found.command.takes(found.args.len()) {
        return Err(found.command.details());
    }
    Ok(found)
}

async fn dispatch(call: &mut Call<'_>, main: &Command, found: &Found<'_>) -> Outcome {
    let name = found.command.name;
    let target = found.target.map_or("", String::as_str);
    if matches!(main.name, "group" | "track") || name.contains("group") || name.contains("track") {
        let refreshed = call.app.refresh_groups().await;
        refreshed.map_err(|error| Stop::Failed(error, m::groups_load_error()))?;
    }
    match main.name {
        "user" => {
            let id = call.user_id(target).await?;
            let user = call.load_user(&id).await?;
            let mut edit = Edit::new(user);
            tidy(&mut edit.now);
            if (found.above, name) == ("", "editor") {
                return editor::open_one(call, Owner::User(edit.now)).await;
            }
            if user::run(call, name, found.above, &mut edit).await? {
                return Ok(());
            }
            let owners = Edit {
                before: Owner::User(edit.before),
                now: Owner::User(edit.now),
            };
            holder::run(call, found.above, name, owners).await
        }
        "group" => {
            let group = call.find_group(target)?;
            let mut edit = Edit::new(group);
            edit.now.remove_expired(time::now());
            if (found.above, name) == ("", "editor") {
                return editor::open_one(call, Owner::Group(edit.now)).await;
            }
            if group::run(call, name, found.above, &mut edit).await? {
                return Ok(());
            }
            let owners = Edit {
                before: Owner::Group(edit.before),
                now: Owner::Group(edit.now),
            };
            holder::run(call, found.above, name, owners).await
        }
        "track" => {
            let track = call.find_track(target)?;
            if name == "editor" {
                return editor::open_track(call, track).await;
            }
            track::run(call, name, track).await
        }
        "log" => log::run(call, name).await,
        "creategroup" => group::create(call).await,
        "deletegroup" => group::delete(call).await,
        "listgroups" => {
            group::list(call);
            Ok(())
        }
        "createtrack" => track::create(call).await,
        "deletetrack" => track::delete(call).await,
        "listtracks" => {
            track::list(call);
            Ok(())
        }
        "editor" => editor::open_all(call).await,
        "applyedits" => editor::apply_edits(call).await,
        "trusteditor" => editor::trust(call).await,
        "bulkupdate" => bulk::run(call).await,
        name => misc::run(call, name).await,
    }
}

// ---- Tab completion -----------------------------------------------------------------------------

fn starting_with(words: impl IntoIterator<Item = String>, start: &str) -> Vec<String> {
    let start = start.to_lowercase();
    words
        .into_iter()
        .filter(|word| word.to_lowercase().starts_with(&start))
        .collect()
}

/// At most this many suggestions are sent
const MAX_SUGGESTIONS: usize = 200;

/// What fits after `/lp`. Gives the place in the input that is replaced, too
pub fn complete(app: &Rc<App>, sender: &Sender, input: &str) -> (usize, Vec<String>) {
    let mut words = split(input, true);
    if words.is_empty() {
        words.push(String::new());
    }
    let start = input.rfind(' ').map_or(0, |at| at + 1);
    // Inside and right after quotes there is nothing to suggest
    let before = input.strip_suffix(words.last().map_or("", |word| word));
    let is_quoted = before.is_none_or(|before| before.ends_with(is_quote));
    if is_quoted || is_disabled(&app.config(), sender) {
        return (start, Vec::new());
    }
    replace_short(&mut words, false);
    let mut out = suggest(app, sender, &words);
    out.truncate(MAX_SUGGESTIONS);
    (start, out)
}

fn suggest(app: &Rc<App>, sender: &Sender, words: &[String]) -> Vec<String> {
    let Some((first, mut rest)) = words.split_first() else {
        return Vec::new();
    };
    let shown = MAIN
        .iter()
        .filter(|main| main.is_shown() && may_any(app, sender, main, &main.scope()));
    if rest.is_empty() {
        return starting_with(shown.map(|main| main.name.to_owned()), first);
    }
    let Some(main) = Command::find(MAIN, first)
        .filter(|main| main.is_shown() && may_any(app, sender, main, &main.scope()))
    else {
        return Vec::new();
    };
    if main.has_target() {
        if let [target] = rest {
            let slot = match main.name {
                "user" => Slot::Players,
                "group" => Slot::Groups,
                _ => Slot::Tracks,
            };
            return fill(app, slot, target);
        }
        rest = &rest[1..];
    }
    let scope = main.scope();
    let mut command = main;
    while !command.children.is_empty() {
        let children = command
            .children
            .iter()
            .filter(|child| may_any(app, sender, child, &scope));
        let Some((word, after)) = rest.split_first() else {
            return Vec::new();
        };
        if after.is_empty() {
            return starting_with(children.map(|child| child.name.to_owned()), word);
        }
        let mut children = children;
        let Some(child) = children.find(|child| child.name.eq_ignore_ascii_case(word)) else {
            return Vec::new();
        };
        command = child;
        rest = after;
    }
    let (at, partial) = (rest.len() - 1, rest.last().map_or("", |word| word));
    let slot = command.slots.get(at).or_else(|| {
        command
            .slots
            .last()
            .filter(|slot| matches!(slot, Slot::Contexts))
    });
    slot.map_or_else(Vec::new, |slot| fill(app, *slot, partial))
}

fn fill(app: &App, slot: Slot, partial: &str) -> Vec<String> {
    match slot {
        Slot::Nothing => Vec::new(),
        Slot::Words(words) => starting_with(words.iter().map(|&word| word.to_owned()), partial),
        Slot::Groups => starting_with(app.groups().into_iter().map(|group| group.name), partial),
        Slot::Tracks => starting_with(app.tracks().into_iter().map(|track| track.name), partial),
        Slot::Players => {
            let players = app.host.players().into_iter();
            starting_with(players.map(|player| player.name), partial)
        }
        Slot::Permissions => fill_permission(app, partial),
        Slot::Contexts => fill_context(app, partial),
    }
}

/// Permissions one part after another, as there can be thousands
fn fill_permission(app: &App, partial: &str) -> Vec<String> {
    let partial = partial.to_lowercase();
    let done = partial.rfind('.').map_or(0, |at| at + 1);
    let mut out: Vec<String> = app
        .known_permissions()
        .into_iter()
        .map(|permission| permission.to_lowercase())
        .filter(|permission| permission.starts_with(&partial))
        .map(|permission| {
            let end = permission[done..]
                .find('.')
                .map_or(permission.len(), |at| done + at);
            permission[..end].to_owned()
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn fill_context(app: &App, partial: &str) -> Vec<String> {
    let possible = app.possible_contexts();
    let Some((key, value)) = partial.split_once('=') else {
        let partial = partial.to_lowercase();
        let mut keys: Vec<String> = possible.iter().map(|(key, _)| key.to_owned()).collect();
        keys.dedup();
        keys.retain(|key| key.contains(&partial));
        return keys.into_iter().map(|key| key + "=").collect();
    };
    let values = possible.values(key).into_iter().map(str::to_owned);
    starting_with(values, value)
        .into_iter()
        .map(|value| format!("{key}={value}"))
        .collect()
}
