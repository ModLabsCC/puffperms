//! What puffperms says to players and the console.

mod plain;

pub use plain::*;

use std::collections::BTreeMap;

use crate::core::action::Action;
use crate::core::context::ContextSet;
use crate::core::duration::{duration_concise, duration_concise_low_accuracy, duration_long};
use crate::core::engine::Tristate;
use crate::core::node::{ChatMetaType, HolderType, Node, NodeKind};
use crate::core::text::{
    AQUA, BLUE, DARK_AQUA, DARK_GRAY, DARK_GREEN, DARK_PURPLE, DARK_RED, GOLD, GRAY, GREEN, RED,
    Text, WHITE, YELLOW, empty, formatted_value, join, lines, text, tr,
};
use crate::core::time;

/// How a user or a group is called in messages
#[derive(Clone, Debug)]
pub struct HolderName {
    pub kind: HolderType,
    /// The UUID or the name of the group
    pub id: String,
    /// The name of the player, or the display name of the group
    pub display: Option<String>,
}

impl HolderName {
    pub fn plain(&self) -> &str {
        self.display.as_deref().unwrap_or(&self.id)
    }

    pub fn formatted(&self) -> Text {
        match (&self.display, self.kind) {
            (Some(display), HolderType::Group) => text(&self.id).append(text(" ")).append(
                empty()
                    .color(WHITE)
                    .append(text("("))
                    .append(text(display))
                    .append(text(")")),
            ),
            _ => text(self.plain()),
        }
    }

    /// What commands take to find this holder again
    pub fn command_name(&self) -> &str {
        match self.kind {
            HolderType::Group => &self.id,
            HolderType::User => self.plain(),
        }
    }
}

pub fn prefixed(message: Text) -> Text {
    empty()
        .append(
            empty()
                .color(GRAY)
                .append(text("["))
                .append(
                    empty()
                        .bold()
                        .append(text("L").color(AQUA))
                        .append(text("P").color(DARK_AQUA)),
                )
                .append(text("]")),
        )
        .append(text(" "))
        .append(message)
}

pub fn format_boolean(value: bool) -> Text {
    if value {
        text("true").color(GREEN)
    } else {
        text("false").color(RED)
    }
}

pub fn format_tristate(value: Tristate) -> Text {
    text(value.name()).color(match value {
        Tristate::True => GREEN,
        Tristate::False => RED,
        Tristate::Undefined => GRAY,
    })
}

pub fn format_colored_value(value: &str) -> Text {
    formatted_value(value)
}

pub fn format_context(key: &str, value: &str) -> Text {
    text(key)
        .color(DARK_AQUA)
        .append(text("="))
        .append(text(value).color(AQUA))
}

pub fn format_context_bracketed(key: &str, value: &str) -> Text {
    empty()
        .color(DARK_GRAY)
        .append(text("("))
        .append(text(key).color(GRAY))
        .append(text("=").color(GRAY))
        .append(text(value).color(WHITE))
        .append(text(")"))
}

pub fn format_context_set(set: &ContextSet) -> Text {
    if set.is_empty() {
        return text("global").color(YELLOW);
    }
    join(
        set.iter().map(|(key, value)| format_context(key, value)),
        ", ",
    )
    .color(GREEN)
}

pub fn format_context_set_bracketed(set: &ContextSet, if_empty: Text) -> Text {
    if set.is_empty() {
        return if_empty;
    }
    join(
        set.iter()
            .map(|(key, value)| format_context_bracketed(key, value)),
        " ",
    )
}

pub fn format_string_list(values: &[String]) -> Text {
    let Some((first, rest)) = values.split_first() else {
        return tr("command.misc.none").color(AQUA);
    };
    rest.iter()
        .fold(text(first).color(DARK_AQUA), |out, value| {
            out.append(text(", ").color(GRAY)).append(text(value))
        })
}

pub fn format_track_path(groups: &[String]) -> Text {
    let Some((first, rest)) = groups.split_first() else {
        return tr("command.track.path.empty").color(GOLD);
    };
    rest.iter()
        .fold(text(first).color(DARK_AQUA), |out, group| {
            out.append(text(" ---> ").color(AQUA)).append(text(group))
        })
}

pub fn format_track_path_at(groups: &[String], highlighted: &str) -> Text {
    if groups.is_empty() {
        return tr("command.track.path.empty").color(AQUA);
    }
    let mut out = empty().color(DARK_AQUA);
    for (index, group) in groups.iter().enumerate() {
        if index > 0 {
            out = out.append(text(" ---> ").color(GRAY));
        }
        let name = text(group);
        out = out.append(if group == highlighted {
            name.color(AQUA)
        } else {
            name
        });
    }
    out
}

pub fn format_track_move(groups: &[String], first: &str, second: &str, reversed: bool) -> Text {
    if groups.is_empty() {
        return tr("command.track.path.empty").color(GOLD);
    }
    let mut out = empty().color(DARK_AQUA);
    let mut highlight = false;
    for (index, group) in groups.iter().enumerate() {
        if index > 0 {
            let arrow = text(if reversed { " <--- " } else { " ---> " });
            out = out.append(arrow.color(if highlight { DARK_RED } else { GRAY }));
        }
        if group == first || group == second {
            highlight = group == first;
            out = out.append(text(group).color(AQUA));
        } else {
            out = out.append(text(group));
        }
    }
    out
}

pub fn format_node_key_with_type(node: &Node) -> Text {
    let (kind, key) = match node.kind() {
        NodeKind::Inheritance(group) => {
            (tr("command.misc.node.inheritance").color(BLUE), text(group))
        }
        NodeKind::Prefix(priority, value) | NodeKind::Suffix(priority, value) => {
            let kind = if matches!(node.kind(), NodeKind::Prefix(..)) {
                tr("command.misc.node.prefix").color(GREEN)
            } else {
                tr("command.misc.node.suffix").color(YELLOW)
            };
            let key = empty()
                .append(quoted(value, "'"))
                .append(text(" "))
                .append(bracketed(
                    GRAY,
                    tr("command.misc.priority-label").args([text(priority)]),
                ));
            (kind, key)
        }
        NodeKind::Meta(name, value) => (
            tr("command.misc.node.meta").color(RED),
            text(name)
                .append(text(" = ").color(GRAY))
                .append(text(value)),
        ),
        NodeKind::Weight(weight) => (tr("command.misc.node.weight").color(AQUA), text(weight)),
        NodeKind::DisplayName(name) => (
            tr("command.misc.node.displayname").color(DARK_PURPLE),
            text(name),
        ),
        NodeKind::Permission | NodeKind::Regex(_) => (
            tr("command.misc.node.permission").color(GRAY),
            text(node.key()),
        ),
    };
    empty()
        .append(bracketed(DARK_GRAY, kind))
        .append(text(" "))
        .append(key)
}

fn bracketed(color: crate::core::text::Color, inner: Text) -> Text {
    empty()
        .color(color)
        .append(text("("))
        .append(inner)
        .append(text(")"))
}

fn quoted(value: &str, quote: &str) -> Text {
    empty()
        .color(WHITE)
        .append(text(quote))
        .append(formatted_value(value))
        .append(text(quote))
}

fn left(node: &Node) -> i64 {
    node.seconds_left(time::now())
}

/// `- key: value`
fn item(key: &str, value: Text) -> Text {
    prefixed(
        empty()
            .color(DARK_AQUA)
            .append(text("- ").color(WHITE))
            .append(tr(key))
            .append(text(": "))
            .append(value),
    )
}

/// The same, one step to the right
fn sub_item(key: &str, value: Text) -> Text {
    prefixed(
        empty()
            .color(DARK_AQUA)
            .append(text("    "))
            .append(tr(key))
            .append(text(": "))
            .append(value),
    )
}

pub fn first_time_setup(label: &str, username: &str) -> Text {
    let command = format!("{label} user {username} permission set luckperms.* true");
    let line = |key: &str, end: &str| prefixed(tr(key).color(DARK_AQUA).append(text(end)));
    let wiki = "https://luckperms.net/wiki/Usage";
    lines([
        line("first-time.no-permissions-setup", ""),
        line("first-time.use-console-to-give-access", "."),
        line("first-time.console-command-prompt", ":"),
        prefixed(
            empty()
                .color(DARK_AQUA)
                .append(text(" "))
                .append(text(">").bold())
                .append(text(" "))
                .append(
                    text(&command)
                        .color(GREEN)
                        .copy(&command)
                        .hover(tr("first-time.click-to-copy")),
                )
                .append(text("\n")),
        ),
        line("first-time.next-step", "."),
        prefixed(
            tr("first-time.wiki-prompt")
                .color(DARK_AQUA)
                .args([text(wiki).color(GRAY).open_url(wiki)]),
        ),
    ])
}

fn action_line(action: &Action) -> Text {
    empty()
        .append(bracketed(
            DARK_GRAY,
            text(action.source_name()).color(YELLOW),
        ))
        .append(text(" "))
        .append(
            empty()
                .color(DARK_GRAY)
                .append(text("["))
                .append(text(action.target.kind.letter()).color(GREEN))
                .append(text("]")),
        )
        .append(text(" "))
        .append(bracketed(DARK_GRAY, text(action.target_name()).color(AQUA)))
}

/// What everybody with `luckperms.log.notify` sees after a change
pub fn log(action: &Action) -> Text {
    let line = |inner: Text| {
        prefixed(
            empty()
                .append(tr("logs.actionlog-prefix").color(DARK_AQUA))
                .append(text(" "))
                .append(text(">").color(DARK_AQUA).bold())
                .append(text(" "))
                .append(inner),
        )
    };
    lines([
        line(action_line(action)),
        line(text(&action.description).color(WHITE)),
    ])
}

pub fn log_entry(position: usize, action: &Action) -> Text {
    let when = tr("duration.since")
        .color(GRAY)
        .args([duration_concise_low_accuracy(
            (time::now() - action.timestamp).max(0),
        )])
        .hover(
            empty()
                .append(tr("duration.date").color(GRAY))
                .append(text(": ").color(GRAY))
                .append(text(time::format(action.timestamp)).color(AQUA)),
        );
    lines([
        prefixed(
            empty()
                .append(text(format!("#{position}")).color(AQUA))
                .append(text(" "))
                .append(bracketed(DARK_GRAY, when))
                .append(text(" "))
                .append(action_line(action)),
        ),
        prefixed(
            empty()
                .append(text("> ").color(GRAY))
                .append(text(&action.description).color(WHITE)),
        ),
    ])
}

fn cause(node: &Node) -> Text {
    let (key, value) = match node.as_meta() {
        Some((key, value)) => (key, formatted_value(value)),
        None => (node.key(), format_boolean(node.value)),
    };
    tr("command.generic.permission.check.info.directly")
        .color(GRAY)
        .args([
            text(node.origin_name()).color(AQUA),
            text(key).color(AQUA),
            value,
            format_context_set(&node.contexts),
        ])
}

pub fn verbose_log_hover_cause(node: &Node) -> Text {
    tr("logs.verbose.hover.cause-key")
        .color(AQUA)
        .append(text(": "))
        .append(cause(node))
}

/// Where a line of a list takes you when you click on it
pub struct Undo<'a> {
    pub label: &'a str,
    /// Whether commands need `global` to mean every context
    pub explicit_global: bool,
}

impl Undo<'_> {
    fn attach(
        &self,
        line: Text,
        node: &Node,
        shown: Text,
        hint: Text,
        holder: &str,
        kind: HolderType,
    ) -> Text {
        let command = node.undo_command(holder, kind, self.explicit_global);
        let hover = lines([
            empty()
                .append(text(">").color(DARK_AQUA))
                .append(text(" "))
                .append(shown),
            empty(),
            hint.color(GRAY),
        ]);
        line.hover(hover)
            .suggest_command(format!("/{} {command}", self.label))
    }
}

fn key_with_value_color(node: &Node) -> Text {
    text(node.key()).color(if node.value { GREEN } else { RED })
}

fn expires_in(node: &Node) -> Text {
    empty()
        .color(DARK_GREEN)
        .append(text("-    "))
        .append(tr("command.generic.info.expires-in"))
        .append(text(" "))
        .append(duration_long(left(node)))
}

pub fn search_node_entry(
    show_node: bool,
    node: &Node,
    holder: &str,
    kind: HolderType,
    undo: &Undo,
) -> Text {
    let mut line = empty()
        .append(text(">").color(DARK_AQUA))
        .append(text(" "))
        .append(text(holder).color(AQUA));
    let parent = node.group_name().is_some() && !show_node;
    if show_node {
        line = line
            .append(text(" - ").color(GRAY))
            .append(bracketed(GRAY, text(node.key())));
    }
    if !parent {
        line = line
            .append(text(" - ").color(GRAY))
            .append(format_boolean(node.value));
    }
    line = line
        .append_if(node.is_temporary(), || {
            text(" ").append(bracketed(
                DARK_GRAY,
                tr("command.generic.info.expires-in")
                    .color(GRAY)
                    .append(text(" "))
                    .append(duration_long(left(node))),
            ))
        })
        .append(text(" "))
        .append(format_context_set_bracketed(&node.contexts, empty()));
    let hint = if parent {
        "command.generic.parent.info.click-to-remove"
    } else {
        "command.generic.permission.info.click-to-remove"
    };
    let hint = tr(hint).args([text(holder)]);
    undo.attach(line, node, key_with_value_color(node), hint, holder, kind)
}

pub fn permission_info_node_entry(node: &Node, holder: &HolderName, undo: &Undo) -> Text {
    let line = empty()
        .append(text(">").color(DARK_AQUA))
        .append(text(" "))
        .append(key_with_value_color(node))
        .append(text(" "))
        .append(format_context_set_bracketed(&node.contexts, empty()));
    let name = holder.command_name();
    let hint = tr("command.generic.permission.info.click-to-remove").args([text(name)]);
    let line = undo.attach(
        line,
        node,
        key_with_value_color(node),
        hint,
        name,
        holder.kind,
    );
    with_expiry(line, node)
}

fn with_expiry(line: Text, node: &Node) -> Text {
    if node.is_temporary() {
        lines([line, expires_in(node)])
    } else {
        line
    }
}

pub fn parent_info_node_entry(node: &Node, holder: &HolderName, undo: &Undo) -> Text {
    let group = node.group_name().unwrap_or_default();
    let name = holder.command_name();
    let hint = tr("command.generic.parent.info.click-to-remove").args([text(name)]);
    let link = undo.attach(
        text(group).color(GREEN),
        node,
        text(group).color(WHITE),
        hint,
        name,
        holder.kind,
    );
    let line = empty()
        .append(text(">").color(DARK_AQUA))
        .append(text(" "))
        .append(link)
        .append(text(" "))
        .append(format_context_set_bracketed(&node.contexts, empty()));
    with_expiry(line, node)
}

/// A line of `/lp user NAME meta info`
pub fn meta_entry(node: &Node, holder: &HolderName, undo: &Undo) -> Text {
    let mut line = empty().append(text("->").color(AQUA)).append(text(" "));
    let origin = node
        .origin
        .as_ref()
        .filter(|origin| origin.kind != holder.kind || origin.name != holder.id);
    let owner = origin.map_or(holder.command_name(), |origin| &origin.name);
    let owner_kind = origin.map_or(holder.kind, |origin| origin.kind);
    let (shown, hint) = if let Some((kind, priority, value)) = node.as_chat_meta() {
        line = line
            .append(text(priority).color(AQUA))
            .append(text(" - ").color(WHITE))
            .append(quoted(value, "'"));
        (
            empty()
                .append(text(priority).color(GREEN))
                .append(text(" - ").color(GRAY))
                .append(text(value).color(WHITE)),
            tr("command.generic.chat-meta.info.click-to-remove")
                .args([text(kind.name()), text(owner)]),
        )
    } else {
        let (key, value) = node.as_meta().unwrap_or_default();
        line = line
            .append(text(key).color(GREEN))
            .append(text(" = ").color(WHITE))
            .append(quoted(value, "'"));
        (
            empty()
                .append(text(key).color(WHITE))
                .append(text(" - ").color(GRAY))
                .append(text(value).color(WHITE)),
            tr("command.generic.meta.info.click-to-remove").args([text(owner)]),
        )
    };
    let from = match origin {
        Some(origin) => text(&origin.name).color(GREEN),
        None => tr("command.generic.info.inherited-from-self").color(GREEN),
    };
    line = line
        .append_if(node.is_temporary(), || {
            text(" ").append(bracketed(
                DARK_GRAY,
                tr("command.generic.info.expires-in")
                    .color(GRAY)
                    .append(text(" "))
                    .append(empty().color(AQUA).append(duration_concise(left(node)))),
            ))
        })
        .append(text(" "))
        .append(bracketed(
            DARK_GRAY,
            tr("command.generic.info.inherited-from")
                .color(GRAY)
                .append(text(" "))
                .append(from),
        ))
        .append(text(" "))
        .append(format_context_set_bracketed(&node.contexts, empty()));
    prefixed(undo.attach(line, node, shown, hint, owner, owner_kind))
}

pub fn apply_edits_success_summary(additions: usize, deletions: usize) -> Text {
    let word = |kind: &str, amount: usize| {
        let end = if amount == 1 { "-singular" } else { "" };
        tr(format!("command.editor.apply-edits.success.{kind}{end}"))
    };
    prefixed(bracketed(
        GRAY,
        tr("command.editor.apply-edits.success-summary").args([
            text(additions).color(GREEN),
            word("additions", additions),
            text(deletions).color(RED),
            word("deletions", deletions),
        ]),
    ))
}

pub fn apply_edit_node(node: &Node) -> Text {
    empty()
        .color(WHITE)
        .append(format_node_key_with_type(node))
        .append(text(" "))
        .append(bracketed(GRAY, format_boolean(node.value)))
        .append_if(!node.contexts.is_empty(), || {
            text(" ").append(format_context_set_bracketed(&node.contexts, empty()))
        })
        .append_if(node.is_temporary(), || {
            text(" ").append(bracketed(GRAY, duration_concise(left(node))))
        })
}

pub fn editor_socket_untrusted(nonce: &str, browser: &str, label: &str, console: bool) -> Text {
    let command = format!("/{label} trusteditor {nonce}");
    let prompt = if console {
        tr("command.editor.socket.untrusted.prompt.runcommand")
            .args([text(&command[1..]).color(GREEN)])
    } else {
        tr("command.editor.socket.untrusted.prompt.click").args([tr(
            "command.editor.socket.untrusted.prompt.click.action",
        )
        .color(GREEN)
        .run_command(&command)])
    };
    lines([
        prefixed(
            tr("command.editor.socket.untrusted")
                .color(AQUA)
                .append(text(".")),
        ),
        prefixed(bracketed(
            DARK_GRAY,
            tr("command.editor.socket.untrusted.sessioninfo")
                .color(GRAY)
                .args([text(nonce).color(WHITE), text(browser).color(WHITE)]),
        )),
        prefixed(empty().color(GRAY).append(prompt)),
    ])
}

/// Everything that `/lp info` shows
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub version: String,
    pub server_version: String,
    pub storage: String,
    pub storage_ok: Option<bool>,
    pub storage_ping: Option<u128>,
    pub messaging: Option<String>,
    pub contexts: ContextSet,
    pub players: usize,
    pub uptime: i64,
    pub users: usize,
    pub groups: usize,
    pub tracks: usize,
}

pub fn info(info: &Info) -> Text {
    let head = |key: &str, value: Text| {
        prefixed(
            empty()
                .color(AQUA)
                .append(text("- ").color(WHITE))
                .append(tr(key))
                .append(text(": "))
                .append(value),
        )
    };
    let mut out = vec![
        prefixed(
            tr("command.info.running-plugin")
                .color(DARK_GREEN)
                .append(text(" "))
                .append(text(format!("puffperms v{}", info.version)).color(AQUA))
                .append(text(".")),
        ),
        item("command.info.platform-key", text("Puffkin").color(WHITE)),
        item(
            "command.info.server-version-key",
            text(&info.server_version).color(WHITE),
        ),
        head("command.info.storage-key", empty()),
        sub_item(
            "command.info.storage-type-key",
            text(&info.storage).color(WHITE),
        ),
    ];
    if let Some(ok) = info.storage_ok {
        out.push(sub_item(
            "command.info.storage.meta.connected-key",
            format_boolean(ok),
        ));
    }
    if let Some(ping) = info.storage_ping {
        out.push(sub_item(
            "command.info.storage.meta.ping-key",
            text(format!("{ping}ms")).color(GREEN),
        ));
    }
    out.extend([
        head(
            "command.info.messaging-key",
            match &info.messaging {
                Some(name) => text(name).color(WHITE),
                None => tr("command.misc.none").color(WHITE),
            },
        ),
        head("command.info.instance-key", empty()),
        sub_item(
            "command.info.static-contexts-key",
            format_context_set_bracketed(&info.contexts, tr("command.misc.none").color(WHITE)),
        ),
        sub_item(
            "command.info.online-players-key",
            text(info.players).color(WHITE),
        ),
        sub_item(
            "command.info.uptime-key",
            empty()
                .color(GRAY)
                .append(duration_concise_low_accuracy(info.uptime)),
        ),
        sub_item(
            "command.info.local-data-key",
            tr("command.info.local-data").color(GRAY).args([
                text(info.users).color(GREEN),
                text(info.groups).color(GREEN),
                text(info.tracks).color(GREEN),
            ]),
        ),
    ]);
    lines(out)
}

pub fn groups_list_entry(group: &HolderName, weight: i32, tracks: &[String]) -> Text {
    prefixed(
        empty()
            .append(text("- ").color(WHITE))
            .append(empty().color(DARK_AQUA).append(group.formatted()))
            .append(text(" - ").color(GRAY))
            .append(text(weight).color(AQUA))
            .append_if(!tracks.is_empty(), || {
                text(" - ").color(GRAY).append(format_string_list(tracks))
            }),
    )
}

pub fn permission_check_result(
    permission: &str,
    result: Tristate,
    processor: Option<&str>,
    node: Option<&Node>,
    contexts: &ContextSet,
) -> Text {
    let none = || tr("command.misc.none").color(AQUA);
    let key = |name: &str| format!("command.generic.permission.check.result.{name}");
    lines([
        prefixed(
            tr(key("title"))
                .color(GREEN)
                .args([text(permission).color(AQUA)])
                .append(text(":")),
        ),
        sub_item(&key("result-key"), format_tristate(result)),
        sub_item(
            &key("processor-key"),
            processor.map_or_else(none, |name| text(name).color(WHITE)),
        ),
        sub_item(&key("cause-key"), node.map_or_else(none, cause)),
        sub_item(
            &key("context-key"),
            format_context_set_bracketed(contexts, none()),
        ),
    ])
}

pub fn invalid_input_empty(what: &str) -> Text {
    prefixed(
        tr(format!("command.misc.invalid-input-empty-{what}"))
            .color(RED)
            .append(text(".")),
    )
}

/// `kind` is empty, `.permission`, `.parent` or `.meta`. `what` is a track or a meta key
fn cleared(key: &str, what: Vec<Text>, amount: usize) -> Text {
    let end = if amount == 1 { "-singular" } else { "" };
    prefixed(
        tr(key).color(GREEN).args(what).append(text(". ")).append(
            empty()
                .append(text("("))
                .append(
                    tr(format!("command.generic.clear.node-removed{end}"))
                        .args([text(amount)])
                        .color(AQUA)
                        .append(text(".")),
                )
                .append(text(")")),
        ),
    )
}

fn name_arg(holder: &HolderName) -> Text {
    empty().color(AQUA).append(holder.formatted())
}

pub fn clear_success(holder: &HolderName, contexts: &ContextSet, amount: usize) -> Text {
    let what = vec![name_arg(holder), format_context_set(contexts)];
    cleared("command.generic.clear", what, amount)
}

pub fn permission_clear_success(holder: &HolderName, contexts: &ContextSet, amount: usize) -> Text {
    let what = vec![name_arg(holder), format_context_set(contexts)];
    cleared("command.generic.permission.clear", what, amount)
}

pub fn parent_clear_success(holder: &HolderName, contexts: &ContextSet, amount: usize) -> Text {
    let what = vec![name_arg(holder), format_context_set(contexts)];
    cleared("command.generic.parent.clear", what, amount)
}

pub fn parent_clear_track_success(
    holder: &HolderName,
    track: &str,
    contexts: &ContextSet,
    amount: usize,
) -> Text {
    let track = text(track).color(AQUA);
    let what = vec![name_arg(holder), track, format_context_set(contexts)];
    cleared("command.generic.parent.clear-track", what, amount)
}

pub fn meta_clear_success(
    holder: &HolderName,
    key: &str,
    contexts: &ContextSet,
    amount: usize,
) -> Text {
    let key = text(key).color(AQUA);
    let what = vec![name_arg(holder), key, format_context_set(contexts)];
    cleared("command.generic.meta.clear", what, amount)
}

pub fn user_info_general(username: &str, uuid: &str, bedrock: bool, online: bool) -> Text {
    let status = if online {
        tr("command.user.info.status.online").color(GREEN)
    } else {
        tr("command.user.info.status.offline").color(RED)
    };
    lines([
        info_title("command.user.info.title", username),
        item("command.user.info.uuid-key", text(uuid).color(WHITE)),
        prefixed(
            empty()
                .color(GRAY)
                .append(text("    "))
                .append(text("("))
                .append(tr("command.user.info.uuid-type-key"))
                .append(text(": "))
                .append(uuid_type(uuid, bedrock))
                .append(text(")")),
        ),
        item("command.user.info.status-key", status),
    ])
}

fn uuid_type(uuid: &str, bedrock: bool) -> Text {
    if bedrock || uuid.starts_with("00000000-0000-0000-") {
        return text("Bedrock").color(AQUA);
    }
    match uuid.as_bytes().get(14) {
        Some(b'4') => tr("command.user.info.uuid-type.mojang").color(DARK_GREEN),
        Some(b'3') => tr("command.user.info.uuid-type.not-mojang").color(DARK_GRAY),
        _ => tr("command.user.info.uuid-type.unknown").color(RED),
    }
}

fn info_title(key: &str, name: &str) -> Text {
    prefixed(
        empty()
            .color(AQUA)
            .append(text(">").bold())
            .append(text(" "))
            .append(tr(key))
            .append(text(": "))
            .append(text(name).color(WHITE)),
    )
}

/// What `/lp user NAME info` and `/lp group NAME info` show in the lower half
pub struct Contextual<'a> {
    /// None for groups
    pub contexts: Option<&'a ContextSet>,
    pub active: bool,
    pub prefix: Option<&'a str>,
    pub suffix: Option<&'a str>,
    pub primary_group: Option<&'a str>,
    pub meta: &'a BTreeMap<String, Vec<String>>,
}

pub fn info_contextual_data(data: &Contextual) -> Text {
    let key = |name: &str| format!("command.generic.contextual-data.{name}");
    let none = || tr(key("null-result")).color(AQUA);
    let value = |value: Option<&str>| value.map_or_else(none, |value| quoted(value, "\""));
    let mode = if data.active {
        tr(key("mode.active-player")).color(DARK_GREEN)
    } else {
        tr(key("mode.server")).color(DARK_GRAY)
    };
    let mut out = vec![prefixed(
        empty()
            .append(text("-").color(WHITE))
            .append(text(" "))
            .append(tr(key("title")).color(GREEN))
            .append(text(": ").color(GREEN))
            .append(bracketed(
                GRAY,
                tr(key("mode.key")).append(text(": ")).append(mode),
            )),
    )];
    if let Some(contexts) = data.contexts {
        out.push(sub_item(
            &key("contexts-key"),
            format_context_set_bracketed(contexts, none()),
        ));
    }
    out.push(sub_item(&key("prefix-key"), value(data.prefix)));
    out.push(sub_item(&key("suffix-key"), value(data.suffix)));
    if let Some(group) = data.primary_group {
        out.push(sub_item(
            &key("primary-group-key"),
            text(group).color(WHITE),
        ));
    }
    let entries = data.meta.iter().flat_map(|(key, values)| {
        values.iter().map(move |value| {
            empty()
                .color(DARK_GRAY)
                .append(text("("))
                .append(text(key).color(GRAY))
                .append(text("=").color(GRAY))
                .append(empty().color(WHITE).append(formatted_value(value)))
                .append(text(")"))
        })
    });
    let meta = if data.meta.is_empty() {
        none()
    } else {
        join(entries, " ")
    };
    out.push(sub_item(&key("meta-key"), meta));
    lines(out)
}

pub fn group_info_general(name: &str, display_name: &str, weight: Option<i32>) -> Text {
    let weight = weight.map_or_else(
        || tr("command.generic.contextual-data.null-result").color(WHITE),
        |weight| text(weight).color(WHITE),
    );
    lines([
        info_title("command.group.info.title", name),
        item(
            "command.group.info.display-name-key",
            text(display_name).color(WHITE),
        ),
        item("command.group.info.weight-key", weight),
    ])
}

/// Something that is not in LuckPerms
pub fn plain_message(message: &str) -> Text {
    prefixed(text(message).color(AQUA))
}

pub fn plain_error(message: &str) -> Text {
    prefixed(text(message).color(RED))
}
