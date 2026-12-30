//! Connects puffperms to Puffkin: commands, events and what the rest needs from the server.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use puffkin_plugin_api::command::{
    Command, CommandNode, CommandSender, CommandSuggestion, CommandSuggestions, SuggestionRequest,
};
use puffkin_plugin_api::command_wit::{ArgumentType, CommandSenderType, StringType};
use puffkin_plugin_api::common::GameMode;
use puffkin_plugin_api::events_wit::{
    PlayerChangedWorldEvent, PlayerChatEvent, PlayerCommandPreprocessEvent,
    PlayerGamemodeChangeEvent, PlayerJoinEvent, PlayerLoginEvent, PlayerPermissionCheckEvent,
    PlayerRespawnEvent, ServerCommandEvent,
};
use puffkin_plugin_api::host::logging;
use puffkin_plugin_api::permission::{Permission, PermissionDefault, PermissionLevel};
use puffkin_plugin_api::player::Player as Handle;
use puffkin_plugin_api::text::TextComponent;
use puffkin_plugin_api::world::World;
use puffkin_plugin_api::{Context, Server, uuid};
use serde_json::Value;

use crate::app::{App, COMMAND_PERMISSION, Host, Level, Player, Sender, VERSION};
use crate::core::context::ContextSet;
use crate::core::text::Text;
use crate::core::time;
use crate::net::{sleep, spawn, within};
use crate::puffcube::Puffcube;
use crate::{chat, commands, languages, messages as m, placeholders};

/// How long Puffkin waits for the storage before it lets the server go on
const START_LIMIT: Duration = Duration::from_secs(8);
const LOGIN_LIMIT: Duration = Duration::from_secs(10);
/// After this time, puffperms tries again to start
const RETRY: Duration = Duration::from_secs(10);
/// Players who did not make it to the server are forgotten after so many seconds
const KEEP_JOINING: i64 = 60;
const CONSOLE_LOCALE: &str = "en_us";

enum State {
    /// The storage is not there yet. Says what is wrong
    Starting(Option<String>),
    Running(Rc<App>),
    Stopped,
}

/// Something that all calls from Puffkin share. `thread_local!` is no help, because every call has
/// its own there
struct Shared<T>(RefCell<T>);

// SAFETY: A plugin has only one thread. Calls take turns, but only where one of them waits, and
// nobody keeps a borrow while they wait: `with` and `set` are over before that
unsafe impl<T> Sync for Shared<T> {}

impl<T> Shared<T> {
    fn with<R>(&self, task: impl FnOnce(&T) -> R) -> R {
        task(&self.0.borrow())
    }

    fn set(&self, value: T) -> T {
        self.0.replace(value)
    }
}

static STATE: Shared<State> = Shared(RefCell::new(State::Starting(None)));
static HOST: Shared<Option<Rc<Puffkin>>> = Shared(RefCell::new(None));

fn host() -> Option<Rc<Puffkin>> {
    HOST.with(Clone::clone)
}

/// puffperms, if it has started
pub fn app() -> Option<Rc<App>> {
    STATE.with(|state| match state {
        State::Running(app) => Some(app.clone()),
        _ => None,
    })
}

async fn wait_for_app(limit: Duration) -> Option<Rc<App>> {
    let step = Duration::from_millis(50);
    for _ in 0..limit.as_millis() / step.as_millis() {
        if let Some(app) = app() {
            return Some(app);
        }
        sleep(step).await;
    }
    app()
}

// ---- The server ---------------------------------------------------------------------------------

struct Joining {
    since: i64,
    contexts: ContextSet,
    is_op: bool,
}

struct Puffkin {
    server: Server,
    context: Context,
    /// The server cannot find those who log in, but already looks at what they may do
    joining: RefCell<HashMap<String, Joining>>,
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn name_of(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Adventure => "adventure",
        GameMode::Spectator => "spectator",
    }
}

fn component(text: &Text, locale: &str) -> TextComponent {
    let mini = |line: &str| {
        let json = TextComponent::from_mini_message(line).to_json();
        serde_json::from_str(&json).unwrap_or_else(|_| Value::String(line.to_owned()))
    };
    TextComponent::from_json(&text.to_json(locale, &mini).to_string())
        .unwrap_or_else(|_| TextComponent::text(&text.plain(locale)))
}

fn write_log(level: Level, line: &str) {
    let level = match level {
        Level::Info => logging::Level::Info,
        Level::Warn => logging::Level::Warn,
        Level::Error => logging::Level::Error,
    };
    logging::log(level, line);
}

impl Puffkin {
    fn find(&self, id: &str) -> Option<Handle> {
        self.server.get_player_by_uuid(uuid::parse(id)?)
    }

    /// Overworld, Nether and End are in one folder, so Puffkin has one name for all of them. Other
    /// worlds have a folder and a name of their own
    fn add_world(&self, out: &mut ContextSet, world: &World) {
        let (name, dimension) = (world.get_id(), world.get_dimension());
        let main = self.server.get_world_by_name("minecraft:overworld");
        let is_main = main.is_none_or(|main| main.get_id() == name);
        out.add("world", short(if is_main { &dimension } else { &name }));
        out.add("dimension-type", short(&dimension));
    }

    fn contexts_of(&self, player: &Handle) -> ContextSet {
        let mut out = ContextSet::default();
        self.add_world(&mut out, &player.get_world());
        out.add("gamemode", name_of(player.get_gamemode()));
        out
    }

    fn has_level(player: &Handle) -> bool {
        player.get_permission_level() != PermissionLevel::Zero
    }

    fn remember(&self, id: &str, player: &Handle) {
        let now = time::now();
        let mut joining = self.joining.borrow_mut();
        joining.retain(|_, other| now - other.since < KEEP_JOINING);
        let player = Joining {
            since: now,
            contexts: self.contexts_of(player),
            is_op: Self::has_level(player),
        };
        joining.insert(id.to_owned(), player);
    }
}

impl Host for Puffkin {
    fn players(&self) -> Vec<Player> {
        let players = self.server.get_all_players();
        let player = |player: &Handle| Player {
            id: player.get_id().to_string(),
            name: player.get_name(),
            locale: player.get_locale(),
        };
        players.iter().map(player).collect()
    }

    fn contexts(&self, id: &str) -> ContextSet {
        if let Some(player) = self.find(id) {
            return self.contexts_of(&player);
        }
        let joining = self.joining.borrow();
        let player = joining.get(id);
        player.map(|it| it.contexts.clone()).unwrap_or_default()
    }

    fn possible_contexts(&self) -> ContextSet {
        let mut out = ContextSet::default();
        for world in self.server.get_all_worlds() {
            self.add_world(&mut out, &world);
        }
        for mode in [
            GameMode::Survival,
            GameMode::Creative,
            GameMode::Adventure,
            GameMode::Spectator,
        ] {
            out.add("gamemode", name_of(mode));
        }
        out
    }

    /// The list of operators can be locked while Puffkin asks for a permission, so this must not
    /// look at it
    fn is_op(&self, id: &str) -> bool {
        match self.find(id) {
            Some(player) => Self::has_level(&player),
            None => self.joining.borrow().get(id).is_some_and(|it| it.is_op),
        }
    }

    fn set_op(&self, id: &str, op: bool) {
        let Some(id) = uuid::parse(id) else {
            return;
        };
        let ops = self.server.get_op_manager();
        let level = self.server.get_op_permission_level();
        let name = self.server.get_player_by_uuid(id).map(|it| it.get_name());
        spawn(async move {
            if op {
                ops.op_player(name.unwrap_or_default(), id, level, false)
                    .await;
            } else {
                ops.deop_player(id).await;
            }
        });
    }

    fn tell(&self, id: &str, text: &Text) {
        if let Some(player) = self.find(id) {
            player.send_system_message(component(text, &player.get_locale()), false);
        }
    }

    fn log(&self, level: Level, line: &str) {
        write_log(level, line);
    }

    fn permissions(&self) -> Vec<String> {
        let permissions = self.server.get_all_permissions();
        permissions.into_iter().map(|it| it.node).collect()
    }

    fn refresh_commands(&self) {
        spawn(async {
            if let Some(host) = host() {
                host.context.reload_commands_for_everyone().await;
            }
        });
    }

    fn run_command(&self, id: &str, command: &str) -> LocalBoxFuture<'static, ()> {
        let player = self.find(id);
        let command = command.trim_start_matches('/').to_owned();
        Box::pin(async move {
            if let (Some(host), Some(player)) = (host(), player) {
                let sender = puffkin_plugin_api::server::CommandSender::Player(player);
                host.server.execute_command(command, sender).await;
            }
        })
    }

    fn server_version(&self) -> String {
        format!(
            "{}, Minecraft {}",
            self.server.get_sys_info().puffkin_version,
            self.server.get_minecraft_version()
        )
    }
}

// ---- Starting and stopping ----------------------------------------------------------------------

pub async fn load(context: Context) -> Result<(), String> {
    let folder = std::path::PathBuf::from(context.get_data_folder());
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("cannot create {}: {error}", folder.display()))?;
    languages::reload(&folder);

    context.register_permission(&Permission {
        node: COMMAND_PERMISSION.to_owned(),
        description:
            "Use /lp. What somebody may do with it depends on the permissions of LuckPerms"
                .to_owned(),
        default: PermissionDefault::Op(PermissionLevel::Four),
        children: Vec::new(),
    })?;
    listen(&context);
    for name in placeholders::NAMES {
        puffkin_plugin_api::placeholders::register(name, async move |request| {
            let id = request.player?.get_id().to_string();
            let value = placeholders::value(&*app()?, &id, name, request.argument.as_deref());
            value.map(|value| TextComponent::from_mini_message(&value))
        })?;
    }
    context
        .register_command(command(), COMMAND_PERMISSION.to_owned())
        .await;

    let host = Rc::new(Puffkin {
        server: context.get_server(),
        context,
        joining: RefCell::default(),
    });
    HOST.set(Some(host.clone()));
    STATE.set(State::Starting(None));
    spawn(start(host, folder));
    wait_for_app(START_LIMIT).await;
    Ok(())
}

/// Tries until it works. A database can need longer than this server
async fn start(host: Rc<Puffkin>, folder: std::path::PathBuf) {
    let mut last = String::new();
    let app = loop {
        match App::start(host.clone(), folder.clone(), Puffcube::default()).await {
            Ok(app) => break app,
            Err(error) => {
                if error != last {
                    write_log(
                        Level::Error,
                        &format!("Cannot start, trying again every 10 seconds: {error}"),
                    );
                }
                STATE.set(State::Starting(Some(error.clone())));
                last = error;
            }
        }
        sleep(RETRY).await;
        if STATE.with(|state| matches!(state, State::Stopped)) {
            return;
        }
    };
    // Everybody who is here already, for example after the plugin was reloaded
    for player in host.players() {
        match app.login(&player.id, &player.name).await {
            Ok(()) => app.joined(&player.id),
            Err(error) => app.warn(&format!("Cannot load {}: {error}", player.name)),
        }
    }
    let contexts = app.static_contexts();
    let server = contexts.iter().find(|(key, _)| *key == "server");
    let place = server.map_or(String::new(), |(_, name)| format!(", server={name}"));
    write_log(
        Level::Info,
        &format!(
            "Version {VERSION} is ready. Storage: {}, messages: {}{place}",
            app.storage.name(),
            app.messages.as_ref().map_or("none", |it| it.name()),
        ),
    );
    STATE.set(State::Running(app.clone()));
    host.refresh_commands();
    languages::refresh(&app).await;
}

pub async fn unload() {
    let state = STATE.set(State::Stopped);
    if let State::Running(app) = state {
        app.stop().await;
    }
    HOST.set(None);
}

// ---- Commands -----------------------------------------------------------------------------------

const NAMES: [&str; 6] = [
    "lp",
    "luckperms",
    "puffperms",
    "perm",
    "perms",
    "permissions",
];

fn command() -> Command {
    let names: Vec<String> = NAMES.map(str::to_owned).into();
    let arguments = CommandNode::argument("command", &ArgumentType::String(StringType::Greedy))
        .suggest(Suggest)
        .run(async |sender, _, args| {
            let input = match args.get_value("command") {
                puffkin_plugin_api::command::Arg::Simple(input) => input,
                puffkin_plugin_api::command::Arg::Msg(input) => input,
                _ => String::new(),
            };
            typed(sender, &input).await;
            Ok(1)
        });
    Command::new(&names, "Manage permissions, groups and tracks")
        .then(arguments)
        .run(async |sender, _, _| {
            typed(sender, "").await;
            Ok(1)
        })
}

/// Who typed a command. Command blocks may not change permissions
fn sender_of(sender: CommandSender) -> Option<Sender> {
    match sender.get_command_sender_type() {
        CommandSenderType::Player(player) => {
            let id = player.get_id().to_string();
            Some(Sender {
                id: Some(id.clone()),
                name: player.get_name(),
                reply: Rc::new(move |text| {
                    if let Some(host) = host() {
                        host.tell(&id, text);
                    }
                }),
            })
        }
        CommandSenderType::Console | CommandSenderType::Rcon => Some(Sender {
            id: None,
            name: "Console".to_owned(),
            reply: Rc::new(move |text| sender.send_message(component(text, CONSOLE_LOCALE))),
        }),
        _ => None,
    }
}

async fn typed(sender: CommandSender, input: &str) {
    let Some(sender) = sender_of(sender) else {
        return;
    };
    match app() {
        Some(app) => commands::run(&app, &sender, NAMES[0], input).await,
        None => {
            let error = STATE.with(|state| match state {
                State::Starting(error) => error.clone(),
                _ => None,
            });
            sender.tell(m::not_ready(sender.is_console().then_some(error).flatten()));
        }
    }
}

struct Suggest;

impl puffkin_plugin_api::commands::CommandSuggestionHandler for Suggest {
    async fn suggest(
        &self,
        sender: CommandSender,
        _: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let nothing = CommandSuggestions {
            start: request.start,
            length: 0,
            values: Vec::new(),
        };
        let (Some(app), Some(sender)) = (app(), sender_of(sender)) else {
            return nothing;
        };
        let (at, values) = commands::complete(&app, &sender, &request.remaining);
        let length = request.remaining.len() - at;
        let (Ok(at), Ok(length)) = (u32::try_from(at), u32::try_from(length)) else {
            return nothing;
        };
        CommandSuggestions {
            start: request.start + at,
            length,
            values: values
                .into_iter()
                .map(|value| CommandSuggestion {
                    value,
                    tooltip: None,
                })
                .collect(),
        }
    }
}

// ---- Events -------------------------------------------------------------------------------------

fn listen(context: &Context) {
    // The server stands still until this is over, so there must be nothing to wait for
    context.listen_mut::<PlayerPermissionCheckEvent>(async |_, event| {
        if let Some(app) = app()
            && let Some(answer) = app.answer(&event.player.get_id().to_string(), &event.permission)
            && answer != event.permission_result
        {
            event.permission_result = answer;
        }
    });

    context.listen_mut::<PlayerLoginEvent>(async |_, event| {
        if event.cancelled {
            return;
        }
        if let Err(message) = log_in(&event.player).await {
            let locale = event.player.get_locale();
            event.kick_message = component(&message, &locale);
            event.cancelled = true;
        }
    });

    context.listen::<PlayerJoinEvent>(async |_, event| {
        let id = event.player.get_id().to_string();
        if let Some(app) = app() {
            app.joined(&id);
        }
        if let Some(host) = host() {
            host.joining.borrow_mut().remove(&id);
        }
    });

    context.listen::<PlayerChangedWorldEvent>(async |_, event| moved(&event.player));
    context.listen::<PlayerGamemodeChangeEvent>(async |_, event| moved(&event.player));
    context.listen::<PlayerRespawnEvent>(async |_, event| moved(&event.player));

    context.listen_mut::<PlayerCommandPreprocessEvent>(async |_, event| {
        if !event.cancelled && is_blocked(&event.command) {
            let locale = event.player.get_locale();
            let text = component(&m::op_disabled(), &locale);
            event.player.send_system_message(text, false);
            event.cancelled = true;
        }
    });
    context.listen_mut::<ServerCommandEvent>(async |_, event| {
        if !event.cancelled && is_blocked(&event.command) {
            write_log(Level::Warn, &m::op_disabled().plain(CONSOLE_LOCALE));
            event.cancelled = true;
        }
    });

    context.listen_mut::<PlayerChatEvent>(async |server, event| {
        if event.cancelled {
            return;
        }
        let Some(app) = app() else {
            return;
        };
        let config = app.config();
        let Some(template) = &config.chat_format else {
            return;
        };
        let Some((_, data)) = app.current(&event.player.get_id().to_string()) else {
            return;
        };
        let name = event.player.get_name();
        let line = chat::format(template, &name, &data.meta, &event.message);
        let everybody = if event.recipients.is_empty() {
            server.get_all_players()
        } else {
            Vec::new()
        };
        for player in event.recipients.iter().chain(&everybody) {
            player.send_system_message(TextComponent::from_mini_message(&line), false);
        }
        write_log(Level::Info, &format!("<{name}> {}", event.message));
        event.cancelled = true;
    });
}

/// Loads somebody before they get on the server
async fn log_in(player: &Handle) -> Result<(), Text> {
    let (id, name) = (player.get_id().to_string(), player.get_name());
    if let Some(host) = host() {
        host.remember(&id, player);
    }
    let Some(app) = wait_for_app(LOGIN_LIMIT).await else {
        // Nobody knows the settings yet, so the safe way counts
        return Err(m::loading_database_error());
    };
    let config = app.config();
    let from = time::millis();
    if let Err(error) = within(LOGIN_LIMIT, "loading", app.login(&id, &name)).await {
        app.warn(&format!("Cannot load the permissions of {name}: {error}"));
        if config.cancel_failed_logins {
            return Err(m::loading_database_error());
        }
    }
    if config.debug_logins {
        let time = time::millis() - from;
        app.host.log(
            Level::Info,
            &format!("{name} ({id}) logs in, loading took {time} ms"),
        );
    }
    Ok(())
}

/// The event comes before the change, so this looks a moment later
fn moved(player: &Handle) {
    let id = player.get_id().to_string();
    spawn(async move {
        sleep(Duration::from_millis(200)).await;
        if let Some(app) = app() {
            app.moved(&id);
        }
    });
}

/// `/op` and `/deop`, if puffperms decides who is an operator
fn is_blocked(line: &str) -> bool {
    let Some(app) = app() else {
        return false;
    };
    let config = app.config();
    if config.enable_ops && !config.auto_op {
        return false;
    }
    let name = line.trim_start().trim_start_matches('/');
    let name = name.split_whitespace().next().unwrap_or_default();
    matches!(short(name), "op" | "deop")
}

/// Shared by everybody who asks with `ipc::send_ipc_message`
pub async fn answer(message: Vec<u8>) -> Result<Vec<u8>, String> {
    let app = app().ok_or("puffperms has not started yet")?;
    crate::api::answer(&app, &message).await
}
