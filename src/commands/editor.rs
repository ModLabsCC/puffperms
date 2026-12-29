//! The web editor: puts groups, tracks and users on the website, and brings back what somebody
//! changed there. While the page is open, it is connected to the server and can save by itself.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::args::{Args, is_name};
use super::{Call, Outcome, Owner, Stop, is_authorized};
use crate::app::{App, Sender, VERSION};
use crate::core::action::{Target, Word, describe};
use crate::core::context::ContextSet;
use crate::core::engine::{Query, is_default_group};
use crate::core::holder::{Group, Holder, HolderId, NodeMap, Track, User};
use crate::core::node::{Node, valid_group_name};
use crate::core::random::parse_uuid;
use crate::core::text::text;
use crate::core::time;
use crate::messages as m;
use crate::net::{Socket, sleep, spawn};
use crate::tree::Tree;
use crate::web::crypto::{self, BrowserKey, Key};
use crate::web::{WebError, is_code};

/// The website shows at most this many users
pub const MAX_USERS: usize = 500;
/// Older sessions are forgotten, as each of them can be big
const MAX_SESSIONS: usize = 20;
/// Browsers that asked to be trusted, for each open editor
const MAX_ASKED: usize = 20;
const APPLY: &str = "luckperms.applyedits";
/// Where a player keeps the browser that they trust
const TRUSTED: &str = "lp-editor-key";
const KEYSTORE: &str = "editor-keystore.json";

/// What was put on the website, to find out later what somebody changed
struct Session {
    code: String,
    nodes: RefCell<HashMap<HolderId, Vec<Node>>>,
    done: Cell<bool>,
}

/// Open editors
#[derive(Default)]
pub struct Store {
    sessions: RefCell<VecDeque<Rc<Session>>>,
    lives: RefCell<HashMap<String, Rc<Live>>>,
    key: OnceCell<Key>,
}

impl Store {
    fn key(&self) -> &Key {
        self.key.get_or_init(Key::random)
    }

    fn session(&self, code: &str) -> Option<Rc<Session>> {
        let sessions = self.sessions.borrow();
        sessions.iter().find(|it| it.code == code).cloned()
    }

    fn remember(&self, code: &str, holders: &[Owner]) {
        let nodes = holders
            .iter()
            .map(|holder| (holder.id(), holder.nodes().to_vec()))
            .collect();
        let mut sessions = self.sessions.borrow_mut();
        sessions.push_back(Rc::new(Session {
            code: code.to_owned(),
            nodes: RefCell::new(nodes),
            done: Cell::new(false),
        }));
        while sessions.len() > MAX_SESSIONS {
            sessions.pop_front();
        }
    }

    fn live(&self, sender: &Sender) -> Option<Rc<Live>> {
        self.lives.borrow().get(sender.id()).cloned()
    }

    /// Tells all open editors that the server stops
    pub async fn close(&self) {
        let lives: Vec<Rc<Live>> = self.lives.borrow_mut().drain().map(|(_, it)| it).collect();
        for live in lives {
            live.say_goodbye(self.key()).await;
        }
    }
}

// ---- What the website gets --------------------------------------------------------------------------

fn holder_json(app: &App, holder: &Owner) -> Value {
    let name = match holder {
        Owner::User(user) => user.display_name().to_owned(),
        Owner::Group(group) => app.group_name(group).plain().to_owned(),
    };
    let id = holder.id();
    let nodes: Vec<Value> = holder.nodes().iter().map(Node::to_json).collect();
    json!({
        "type": id.kind().name(),
        "id": id.name(),
        "displayName": name,
        "nodes": nodes,
    })
}

fn payload(
    app: &App,
    sender: &Sender,
    label: &str,
    holders: &[Owner],
    tracks: &[Track],
) -> Map<String, Value> {
    let mut contexts = app.possible_contexts();
    for node in holders.iter().flat_map(|holder| holder.nodes().iter()) {
        contexts.merge(&node.contexts);
    }
    let holders: Vec<Value> = holders.iter().map(|it| holder_json(app, it)).collect();
    let tracks: Vec<Value> = tracks
        .iter()
        .map(|track| json!({ "type": "track", "id": track.name, "groups": track.groups }))
        .collect();
    let mut out = Map::new();
    out.insert(
        "metadata".to_owned(),
        json!({
            "commandAlias": label,
            "uploader": app.uploader(sender),
            "time": u64::try_from(time::millis()).unwrap_or_default(),
            "pluginVersion": VERSION,
            "platform": "Puffkin",
        }),
    );
    out.insert("permissionHolders".to_owned(), holders.into());
    out.insert("tracks".to_owned(), tracks.into());
    let known = Tree::new(app.known_permissions()).endings();
    out.insert("knownPermissions".to_owned(), known.into());
    out.insert("potentialContexts".to_owned(), contexts.to_json());
    out
}

async fn upload(app: &App, data: Map<String, Value>, holders: &[Owner]) -> Result<String, Stop> {
    let code = app.web.upload(&Value::Object(data)).await;
    let code = code.map_err(|error| failed(error, false))?;
    app.kept.editor.remember(&code, holders);
    Ok(code)
}

/// What to say if the website cannot be reached
pub fn failed(error: WebError, generic: bool) -> Stop {
    match (error, generic) {
        (WebError::Status(status), false) => Stop::Say(m::editor_http_request_failure(
            status,
            WebError::reason(status),
        )),
        (WebError::Status(status), true) => Stop::Say(m::generic_http_request_failure(
            status,
            WebError::reason(status),
        )),
        (WebError::Unreachable(error), false) => {
            Stop::Failed(error, m::editor_http_unknown_failure())
        }
        (WebError::Unreachable(error), true) => {
            Stop::Failed(error, m::generic_http_unknown_failure())
        }
    }
}

/// Groups in the order of the website
fn sorted_groups(app: &App, keep: impl Fn(&Group) -> bool) -> Vec<Owner> {
    let mut groups: Vec<(i32, Group)> = app
        .groups()
        .into_iter()
        .filter(|group| keep(group))
        .map(|group| (app.with_world(|world| world.weight(&group)), group))
        .map(|(weight, group)| (weight.unwrap_or(0), group))
        .collect();
    groups.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    groups.into_iter().map(|it| Owner::Group(it.1)).collect()
}

/// Users who have one of the nodes that count, or all of them
async fn sorted_users(
    call: &Call<'_>,
    keep: impl Fn(&User) -> bool,
    offline: bool,
) -> Result<Vec<Owner>, Stop> {
    let app = call.app;
    let mut users = app.loaded_users();
    users.retain(&keep);
    if offline && users.len() < MAX_USERS {
        let known: BTreeSet<String> = users.iter().map(|user| user.id.clone()).collect();
        let stored = app.storage.users.all_users().await;
        let mut stored = stored.map_err(|error| Stop::Failed(error, m::user_load_error()))?;
        stored.retain(|user| !known.contains(&user.id) && keep(user));
        stored.sort_by(|a, b| a.id.cmp(&b.id));
        stored.truncate(MAX_USERS - users.len());
        users.extend(stored);
    }
    let mut users: Vec<(i32, User)> = users
        .into_iter()
        .map(|user| {
            let data = app.data(Owner::User(user.clone()).subject(), &Query::EVERYTHING);
            (data.meta.weight.unwrap_or(0), user)
        })
        .collect();
    users.sort_by(|(a_weight, a), (b_weight, b)| {
        let name = |user: &User| user.display_name().to_lowercase();
        b_weight
            .cmp(a_weight)
            .then_with(|| b.username.is_some().cmp(&a.username.is_some()))
            .then_with(|| name(a).cmp(&name(b)))
    });
    Ok(users.into_iter().map(|it| Owner::User(it.1)).collect())
}

// ---- Commands -----------------------------------------------------------------------------------------

/// `/lp editor [all|online|users|groups] [filter]`
pub async fn open_all(call: &mut Call<'_>) -> Outcome {
    let kind = call.args.find(0).unwrap_or_default().to_lowercase();
    let (users, groups, offline) = match kind.as_str() {
        "online" => (true, true, false),
        "users" => (true, false, true),
        "groups" => (false, true, true),
        _ => (true, true, true),
    };
    let is_kind = matches!(kind.as_str(), "" | "all" | "online" | "users" | "groups");
    let filter = call.args.find(if is_kind { 1 } else { 0 });
    let filter = filter.map(|filter| filter.to_lowercase());
    let synced = call.app.sync().await;
    synced.map_err(|error| Stop::Failed(error, m::groups_load_error()))?;

    let mut holders = Vec::new();
    let mut tracks = Vec::new();
    if groups {
        holders = sorted_groups(call.app, |_| true);
        tracks = call.app.tracks();
    }
    if users {
        let keep = |user: &User| {
            filter.as_ref().is_none_or(|filter| {
                let mut nodes = user.nodes.iter();
                nodes.any(|node| node.key().to_lowercase().starts_with(filter))
            })
        };
        holders.extend(sorted_users(call, keep, offline).await?);
    }
    open(call, holders, tracks).await
}

/// `/lp user NAME editor`, and the same for a group with its members
pub async fn open_one(call: &mut Call<'_>, owner: Owner) -> Outcome {
    let mut holders = vec![owner.clone()];
    if let Owner::Group(group) = &owner {
        let name = group.name.clone();
        let in_group = |nodes: &NodeMap| nodes.iter().any(|it| it.group_name() == Some(&name));
        holders.extend(sorted_groups(call.app, |it| in_group(&it.nodes)));
        holders.extend(sorted_users(call, |it| in_group(&it.nodes), true).await?);
    }
    let mut seen = BTreeSet::new();
    holders.retain(|holder| seen.insert(holder.id()));
    open(call, holders, Vec::new()).await
}

/// `/lp track NAME editor`
pub async fn open_track(call: &mut Call<'_>, track: Track) -> Outcome {
    let mut holders = sorted_groups(call.app, |group| track.contains(&group.name));
    let in_track = |user: &User| {
        let mut parents = user.nodes.iter().filter_map(Node::group_name);
        parents.any(|group| track.contains(group))
    };
    holders.extend(sorted_users(call, in_track, true).await?);
    open(call, holders, vec![track]).await
}

async fn open(call: &Call<'_>, mut holders: Vec<Owner>, mut tracks: Vec<Track>) -> Outcome {
    if holders.is_empty() && tracks.is_empty() {
        return Err(m::editor_no_match().into());
    }
    let nowhere = ContextSet::default();
    holders
        .retain(|holder| call.view(holder).is_ok() && call.check_owner(holder, &nowhere).is_ok());
    tracks.retain(|track| call.view_track(track).is_ok());
    if holders.is_empty() && tracks.is_empty() {
        return Err(m::command_no_permission().into());
    }
    call.tell(m::editor_start());
    let (app, sender) = (call.app, call.sender);
    let mut data = payload(app, sender, call.label, &holders, &tracks);
    let live = match app.web.open_channel().await {
        Ok((channel, socket)) => {
            data.insert(
                "socket".to_owned(),
                json!({
                    "protocolVersion": crypto::PROTOCOL,
                    "channelId": channel,
                    "publicKey": app.kept.editor.key().public(),
                }),
            );
            Some(Live::start(call, socket, &holders, &tracks))
        }
        // Then changes come back with a command
        Err(WebError::Status(502 | 503)) => None,
        Err(error) => {
            app.warn(&format!("The web editor cannot connect: {error:?}"));
            None
        }
    };
    match upload(app, data, &holders).await {
        Ok(code) => {
            call.tell(m::editor_url(&format!("{}{code}", app.config().editor_url)));
            Ok(())
        }
        Err(stop) => {
            if let Some(live) = live {
                live.end(app).await;
            }
            Err(stop)
        }
    }
}

/// `/lp applyedits CODE [--force]`
pub async fn apply_edits(call: &mut Call<'_>) -> Outcome {
    let force = call.args.remove_flag("--force");
    let code = call.args.get(0)?;
    if !is_code(&code) {
        return Err(m::apply_edits_invalid_code(&code).into());
    }
    let data = call.app.web.download(&code).await;
    let data = data.map_err(|error| failed(error, false))?;
    if !data.is_object() {
        return Err(m::apply_edits_unable_to_read(&code).into());
    }
    apply(call, &code, &data, None, force).await
}

/// `/lp trusteditor NONCE`
pub async fn trust(call: &mut Call<'_>) -> Outcome {
    let nonce = call.args.get(0)?;
    if nonce.is_empty() {
        return Err(m::apply_edits_invalid_code(&nonce).into());
    }
    let Some(live) = call.app.kept.editor.live(call.sender) else {
        return Err(m::editor_socket_trust_failure().into());
    };
    let key = live.asked.borrow().get(&nonce).cloned();
    let Some(key) = key.filter(|_| live.browser.borrow().is_none()) else {
        return Err(m::editor_socket_trust_failure().into());
    };
    remember_trusted(call, &key.hash()).await?;
    *live.browser.borrow_mut() = Some(key);
    live.last_ping.set(time::now());
    let reply = json!({ "type": "hello-reply", "nonce": nonce, "state": "trusted" });
    live.send(call.app, &reply).await;
    call.tell(m::editor_socket_trust_success());
    Ok(())
}

// ---- Trusted browsers ---------------------------------------------------------------------------------

fn console_keys(app: &App) -> Vec<String> {
    let file = std::fs::read(app.folder.join(KEYSTORE)).unwrap_or_default();
    let file: Value = serde_json::from_slice(&file).unwrap_or_default();
    let keys = file["consoleKeys"].as_array().into_iter().flatten();
    keys.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn is_trusted(app: &Rc<App>, sender: &Sender, hash: &str) -> bool {
    match &sender.id {
        None => console_keys(app).iter().any(|key| key == hash),
        Some(id) => app
            .current(id)
            .is_some_and(|(_, data)| data.meta.selected.get(TRUSTED).is_some_and(|it| it == hash)),
    }
}

async fn remember_trusted(call: &Call<'_>, hash: &str) -> Outcome {
    let Some(id) = &call.sender.id else {
        let mut keys = console_keys(call.app);
        keys.push(hash.to_owned());
        let file = json!({
            "_comment": "This file stores a list of trusted editor public keys",
            "consoleKeys": keys,
        });
        let text = serde_json::to_string_pretty(&file).unwrap_or_default();
        return std::fs::write(call.app.folder.join(KEYSTORE), text)
            .map_err(|error| Stop::Failed(error.to_string(), m::editor_socket_trust_failure()));
    };
    let before = call.load_user(id).await?;
    let mut now = before.clone();
    now.nodes
        .remove_if(|node| node.as_meta().is_some_and(|(key, _)| key == TRUSTED));
    now.nodes.add(Node::meta(TRUSTED, hash));
    now.give_default_if_needed();
    call.save_user(&before, &now).await
}

// ---- What somebody changed ------------------------------------------------------------------------------

/// Applies the changes that the website put under a code
async fn apply(
    call: &Call<'_>,
    code: &str,
    data: &Value,
    live: Option<&Live>,
    force: bool,
) -> Outcome {
    let session = data["sessionId"].as_str().unwrap_or_default();
    let session = call.app.kept.editor.session(session);
    match &session {
        None if !force => return Err(m::apply_edits_session_unknown(code, call.label).into()),
        Some(session) if session.done.get() && !force => {
            return Err(m::apply_edits_session_applied_already(code, call.label).into());
        }
        _ => {}
    }
    let list = |key: &str| data[key].as_array().cloned().unwrap_or_default();
    let mut work = false;
    for change in list("changes") {
        work |= tell_problem(
            call,
            apply_change(call, &change, session.as_deref(), live).await,
        );
    }
    for id in list("userDeletions") {
        work |= tell_problem(call, delete_user(call, &id, live).await);
    }
    for name in list("groupDeletions") {
        work |= tell_problem(call, delete_group(call, &name, live).await);
    }
    for name in list("trackDeletions") {
        work |= tell_problem(call, delete_track(call, &name, live).await);
    }
    if let Some(session) = session {
        session.done.set(true);
        session.nodes.borrow_mut().clear();
    }
    if !work {
        call.tell(m::apply_edits_target_no_changes_present());
    }
    Ok(())
}

/// One change that does not work does not stop the others
fn tell_problem(call: &Call, result: Result<bool, Stop>) -> bool {
    match result {
        Ok(changed) => changed,
        Err(Stop::Say(text)) => {
            call.tell(text);
            false
        }
        Err(Stop::Failed(error, text)) => {
            call.app.warn(&error);
            call.tell(text);
            false
        }
        Err(Stop::Usage) => false,
    }
}

async fn apply_change(
    call: &Call<'_>,
    change: &Value,
    session: Option<&Session>,
    live: Option<&Live>,
) -> Result<bool, Stop> {
    let id = change["id"].as_str().unwrap_or_default();
    match change["type"].as_str().unwrap_or_default() {
        "user" => {
            let Some(uuid) = parse_uuid(id) else {
                return Err(m::apply_edits_target_user_not_uuid(id).into());
            };
            let user = call.app.load_user(&uuid).await.map_err(|error| {
                Stop::Failed(error, m::apply_edits_target_user_unable_to_load(&uuid))
            })?;
            apply_nodes(call, Owner::User(user), change, session).await
        }
        "group" => {
            let name = id.to_lowercase();
            if !valid_group_name(&name) || !is_name(&name) {
                return Err(m::group_invalid_entry(id).into());
            }
            let known = call.app.group(&name);
            let is_new = known.is_none();
            let group = known.unwrap_or_else(|| Group::new(&name));
            if is_new {
                call.modify(&group)?;
                let created = call.app.save_group(&Group::default(), &group).await;
                created.map_err(|error| Stop::Failed(error, m::create_error(text(&name))))?;
                if let Some(live) = live {
                    live.holders.borrow_mut().push(group.id());
                }
            }
            let changed = apply_nodes(call, Owner::Group(group), change, session).await?;
            Ok(changed || is_new)
        }
        "track" => apply_track(call, &id.to_lowercase(), change, live).await,
        other => Err(m::apply_edits_unknown_type(other).into()),
    }
}

async fn apply_nodes(
    call: &Call<'_>,
    before: Owner,
    change: &Value,
    session: Option<&Session>,
) -> Result<bool, Stop> {
    call.modify(&before)?;
    call.check_owner(&before, &ContextSet::default())?;
    let mut wanted = NodeMap::default();
    wanted.replace(Node::list_from_json(&change["nodes"]));
    let mut now = before.clone();
    let shown = session.and_then(|it| it.nodes.borrow().get(&before.id()).cloned());
    match shown {
        // What changed on the server in the meantime stays
        Some(shown) => {
            let mut map = NodeMap::default();
            map.replace(shown);
            let (removed, added) = map.changes_to(&wanted);
            now.nodes_mut().apply(&removed, &added);
        }
        None => now.nodes_mut().replace(wanted.to_vec()),
    }
    now.give_default();
    let (removed, added) = before.nodes().changes_to(now.nodes());
    if removed.is_empty() && added.is_empty() {
        return Ok(false);
    }
    call.save(&super::Edit {
        before,
        now: now.clone(),
    })
    .await?;
    for (word, nodes) in [("add", &added), ("remove", &removed)] {
        for node in nodes {
            let value = node.value.to_string();
            let words = ["webeditor", word, node.key(), &value].map(Word::from);
            let words = words.into_iter().chain([(&node.contexts).into()]);
            call.app.log(call.sender, now.target(), describe(words));
        }
    }
    let name = call.name(&now).formatted();
    call.tell(m::apply_edits_success(now.id().kind().name(), name));
    call.tell(m::apply_edits_success_summary(added.len(), removed.len()));
    for node in &added {
        call.tell(m::apply_edits_diff_added(node));
    }
    for node in &removed {
        call.tell(m::apply_edits_diff_removed(node));
    }
    Ok(true)
}

async fn apply_track(
    call: &Call<'_>,
    name: &str,
    change: &Value,
    live: Option<&Live>,
) -> Result<bool, Stop> {
    if !is_name(name) {
        return Err(m::track_invalid_entry(name).into());
    }
    let known = call.app.track(name);
    let is_new = known.is_none();
    let mut track = known.unwrap_or_else(|| Track {
        name: name.to_owned(),
        groups: Vec::new(),
    });
    call.modify_track(&track)?;
    let before = track.groups.clone();
    let groups = change["groups"].as_array().into_iter().flatten();
    let after: Vec<String> = groups
        .filter_map(Value::as_str)
        .map(str::to_lowercase)
        .collect();
    if before == after && !is_new {
        return Ok(false);
    }
    let missing = |from: &[String], other: &[String]| -> Vec<String> {
        let missing = from.iter().filter(|group| !other.contains(group));
        missing.cloned().collect()
    };
    let (added, removed) = (missing(&after, &before), missing(&before, &after));
    track.groups.clone_from(&after);
    call.save_track(&track).await?;
    if let Some(live) = live.filter(|_| is_new) {
        live.tracks.borrow_mut().push(name.to_owned());
    }
    let log = |word: &str, what: &str| {
        let words = ["webeditor", word, what].map(Word::from);
        call.app
            .log(call.sender, Target::track(name), describe(words));
    };
    if missing(&before, &removed) != missing(&after, &added) {
        log("reorder", &format!("[{}]", after.join(", ")));
    }
    added.iter().for_each(|group| log("add", group));
    removed.iter().for_each(|group| log("remove", group));
    call.tell(m::apply_edits_success("track", text(name)));
    call.tell(m::apply_edits_success_summary(added.len(), removed.len()));
    call.tell(m::apply_edits_track_before(&before));
    call.tell(m::apply_edits_track_after(&after));
    Ok(true)
}

fn log_deleted(call: &Call, target: Target) {
    let words = ["webeditor", "delete"].map(Word::from);
    call.app.log(call.sender, target, describe(words));
}

async fn delete_user(call: &Call<'_>, id: &Value, live: Option<&Live>) -> Result<bool, Stop> {
    let id = id.as_str().unwrap_or_default();
    let Some(uuid) = parse_uuid(id) else {
        return Err(m::apply_edits_target_user_not_uuid(id).into());
    };
    let before = call.load_user(&uuid).await?;
    call.modify(&before)?;
    let mut now = before.clone();
    now.nodes.replace([]);
    now.primary_group = None;
    now.give_default_if_needed();
    let name = App::user_name(&before).formatted();
    call.app
        .save_user(&before, &now)
        .await
        .map_err(|error| Stop::Failed(error, m::delete_error(name.clone())))?;
    // The name of somebody who is online is still needed
    if call.app.online(&uuid).is_none() {
        let deleted = call.app.storage.names.delete_player(&uuid).await;
        deleted.map_err(|error| Stop::Failed(error, m::delete_error(name.clone())))?;
    }
    call.tell(m::delete_success(name));
    log_deleted(call, Target::user(&uuid, before.username.as_deref()));
    if let Some(live) = live {
        live.forget(&before.id());
    }
    Ok(true)
}

async fn delete_group(call: &Call<'_>, name: &Value, live: Option<&Live>) -> Result<bool, Stop> {
    let name = name.as_str().unwrap_or_default().to_lowercase();
    if is_default_group(&name) {
        return Err(m::delete_group_error_default().into());
    }
    let Some(group) = call.app.group(&name) else {
        return Ok(false);
    };
    call.modify(&group)?;
    call.check_owner(&group, &ContextSet::default())?;
    let shown = call.app.group_name(&group).formatted();
    let deleted = call.app.delete_group(&name).await;
    deleted.map_err(|error| Stop::Failed(error, m::delete_error(shown.clone())))?;
    call.tell(m::delete_success(shown));
    log_deleted(call, Target::group(&name));
    if let Some(live) = live {
        live.forget(&group.id());
    }
    Ok(true)
}

async fn delete_track(call: &Call<'_>, name: &Value, live: Option<&Live>) -> Result<bool, Stop> {
    let name = name.as_str().unwrap_or_default().to_lowercase();
    let Some(track) = call.app.track(&name) else {
        return Ok(false);
    };
    call.modify_track(&track)?;
    let deleted = call.app.delete_track(&name).await;
    deleted.map_err(|error| Stop::Failed(error, m::delete_error(text(&name))))?;
    call.tell(m::delete_success(text(&name)));
    log_deleted(call, Target::track(&name));
    if let Some(live) = live {
        live.tracks.borrow_mut().retain(|it| *it != name);
    }
    Ok(true)
}

// ---- The open page ----------------------------------------------------------------------------------------

const UNUSED: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_secs(10);
/// The page says something every 10 seconds. Without a word for so long, it is gone
const SILENT_SECONDS: i64 = 60;
const ASKING_SECONDS: i64 = 5 * 60;

/// The connection to an open web editor. LuckPerms' website and the server only trust messages that
/// the other one signed, and a new browser has to be trusted by whoever opened the editor
struct Live {
    sender: Sender,
    label: String,
    socket: Socket,
    /// What the page shows, for the next session
    holders: RefCell<Vec<HolderId>>,
    tracks: RefCell<Vec<String>>,
    browser: RefCell<Option<BrowserKey>>,
    asked: RefCell<HashMap<String, BrowserKey>>,
    since: i64,
    last_ping: Cell<i64>,
    closed: Cell<bool>,
    complained: Cell<bool>,
}

impl Live {
    fn start(call: &Call, socket: Socket, holders: &[Owner], tracks: &[Track]) -> Rc<Self> {
        let live = Rc::new(Self {
            sender: call.sender.clone(),
            label: call.label.to_owned(),
            socket,
            holders: RefCell::new(holders.iter().map(Holder::id).collect()),
            tracks: RefCell::new(tracks.iter().map(|it| it.name.clone()).collect()),
            browser: RefCell::default(),
            asked: RefCell::default(),
            since: time::now(),
            last_ping: Cell::default(),
            closed: Cell::default(),
            complained: Cell::default(),
        });
        let id = live.sender.id().to_owned();
        let store = &call.app.kept.editor;
        store.lives.borrow_mut().insert(id, live.clone());

        let (app, this) = (call.app.clone(), live.clone());
        call.app.run(async move {
            while let Some(frame) = this.socket.receive().await {
                if this.closed.get() {
                    break;
                }
                if !this.sender.is_console() && app.online(this.sender.id()).is_none() {
                    this.say_goodbye(app.kept.editor.key()).await;
                    break;
                }
                if let Err(problem) = this.hear(&app, &frame).await
                    && !this.complained.replace(true)
                {
                    app.warn(&format!("Ignored a message of the web editor: {problem}"));
                }
            }
            this.end(&app).await;
        });
        let (app, this) = (call.app.clone(), live.clone());
        call.app.run(async move {
            sleep(UNUSED).await;
            loop {
                let silent = time::now() - this.last_ping.get() > SILENT_SECONDS;
                // Somebody has to come back to the game first to trust the browser
                let asks = this.browser.borrow().is_none()
                    && !this.asked.borrow().is_empty()
                    && time::now() - this.since < ASKING_SECONDS;
                if this.closed.get() || (silent && !asks) {
                    return this.end(&app).await;
                }
                sleep(LOOK_AGAIN).await;
            }
        });
        live
    }

    fn forget(&self, id: &HolderId) {
        self.holders.borrow_mut().retain(|it| it != id);
    }

    async fn send(&self, app: &App, message: &Value) {
        let frame = app.kept.editor.key().sign(message);
        if let Err(error) = self.socket.send(frame).await
            && !self.closed.get()
        {
            app.warn(&format!("Cannot answer the web editor: {error}"));
        }
    }

    async fn say_goodbye(&self, key: &Key) {
        self.closed.set(true);
        let frame = key.sign(&json!({ "type": "pong", "ok": false }));
        let _ = self.socket.send(frame).await;
        self.socket.close().await;
    }

    async fn end(self: &Rc<Self>, app: &App) {
        if !self.closed.replace(true) {
            self.socket.close().await;
        }
        let mut lives = app.kept.editor.lives.borrow_mut();
        lives.retain(|_, live| !Rc::ptr_eq(live, self));
    }

    async fn hear(self: &Rc<Self>, app: &Rc<App>, frame: &str) -> Result<(), String> {
        let browser = self.browser.borrow().clone();
        let (message, is_signed) =
            crypto::open(frame, browser.as_ref()).ok_or("it is not complete")?;
        let kind = message["type"].as_str().unwrap_or_default();
        if kind == "hello" {
            return self.hello(app, &message).await;
        }
        if !is_signed {
            return Err("the signature is wrong".to_owned());
        }
        match kind {
            "connected" => self.sender.tell(m::editor_socket_connected()),
            "ping" => {
                self.last_ping.set(time::now());
                self.send(app, &json!({ "type": "pong", "ok": true })).await;
            }
            "change-request" => {
                if !is_authorized(app, &self.sender, APPLY) {
                    self.sender.tell(m::command_no_permission());
                    return Err(format!("{} lacks {APPLY}", self.sender.name));
                }
                let code = message["code"].as_str().unwrap_or_default();
                if !is_code(code) {
                    return Err("the code is wrong".to_owned());
                }
                let accepted = json!({ "type": "change-response", "state": "accepted" });
                self.send(app, &accepted).await;
                let (app, this, code) = (app.clone(), self.clone(), code.to_owned());
                // The page still wants answers to its pings
                spawn(async move { this.change(&app, &code).await });
            }
            other => return Err(format!("{other:?} is unknown")),
        }
        Ok(())
    }

    async fn hello(&self, app: &Rc<App>, message: &Value) -> Result<(), String> {
        let word = |key: &str| {
            let word = message[key].as_str().filter(|word| !word.is_empty());
            word.ok_or_else(|| format!("{key} is missing"))
        };
        let nonce = word("nonce")?;
        let key = BrowserKey::parse(word("publicKey")?).ok_or("the key is wrong")?;
        let session = app.kept.editor.session(word("sessionId")?);
        let known = self.browser.borrow().clone();
        let state = if known.as_ref().is_some_and(|known| *known != key) {
            "rejected"
        } else if session.is_none_or(|session| session.done.get()) {
            "invalid"
        } else if is_trusted(app, &self.sender, &key.hash()) {
            "accepted"
        } else {
            "untrusted"
        };
        self.send(
            app,
            &json!({ "type": "hello-reply", "nonce": nonce, "state": state }),
        )
        .await;
        match state {
            "untrusted" => {
                if self.asked.borrow().len() >= MAX_ASKED || !is_code(&nonce.replace('-', "")) {
                    return Err("too many browsers want to connect".to_owned());
                }
                // Anybody who knows the address of the page could write this
                let browser: String = message["browser"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(60)
                    .collect();
                self.asked.borrow_mut().insert(nonce.to_owned(), key);
                self.sender.tell(m::editor_socket_untrusted(
                    nonce,
                    &browser,
                    &self.label,
                    self.sender.is_console(),
                ));
            }
            "accepted" => {
                self.last_ping.set(time::now());
                *self.browser.borrow_mut() = Some(key);
                self.sender.tell(match known {
                    Some(_) => m::editor_socket_reconnected(),
                    None => m::editor_socket_connected(),
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// Somebody clicked on save
    async fn change(&self, app: &Rc<App>, code: &str) {
        let data = app.web.download(code).await;
        let guard = app.commands.lock().await;
        let call = Call {
            app,
            sender: &self.sender,
            label: &self.label,
            permission: APPLY.to_owned(),
            args: Args::new(&[]),
        };
        let result = match data {
            Ok(data) => {
                call.tell(m::editor_socket_changes_received());
                apply(&call, code, &data, Some(self), false).await
            }
            Err(error) => Err(failed(error, false)),
        };
        let worked = result.is_ok();
        tell_problem(&call, result.map(|()| true));
        if !worked {
            return;
        }
        let next = self.next_session(&call).await;
        drop(guard);
        match next {
            Ok(next) => {
                let applied = json!({ "type": "change-response", "state": "applied", "newSessionCode": next });
                self.send(app, &applied).await;
            }
            Err(stop) => {
                tell_problem(&call, Err(stop));
            }
        }
    }

    /// Puts the same users, groups and tracks on the website again
    async fn next_session(&self, call: &Call<'_>) -> Result<String, Stop> {
        let ids = self.holders.borrow().clone();
        let mut holders = Vec::with_capacity(ids.len());
        for id in ids {
            match id {
                HolderId::User(id) => holders.push(Owner::User(call.load_user(&id).await?)),
                HolderId::Group(name) => holders.extend(call.app.group(&name).map(Owner::Group)),
            }
        }
        let names = self.tracks.borrow().clone();
        let tracks: Vec<Track> = names.iter().filter_map(|it| call.app.track(it)).collect();
        let data = payload(call.app, call.sender, call.label, &holders, &tracks);
        upload(call.app, data, &holders).await
    }
}
