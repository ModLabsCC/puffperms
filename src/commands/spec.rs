//! All commands with their arguments and permissions. They are the same as in LuckPerms.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use crate::core::text::{DARK_AQUA, GREEN, Text, empty, join, text, tr};
use crate::messages;

pub struct Arg {
    name: &'static str,
    /// What the player sees, if that is not the name
    shown: &'static str,
    required: bool,
}

const fn need(name: &'static str) -> Arg {
    need_as(name, name)
}

const fn may(name: &'static str) -> Arg {
    may_as(name, name)
}

const fn need_as(name: &'static str, shown: &'static str) -> Arg {
    Arg {
        name,
        shown,
        required: true,
    }
}

const fn may_as(name: &'static str, shown: &'static str) -> Arg {
    Arg {
        name,
        shown,
        required: false,
    }
}

const CONTEXT: Arg = may("context...");

impl Arg {
    fn pretty(&self) -> Text {
        if self.required {
            messages::required_argument(self.shown)
        } else {
            messages::optional_argument(self.shown)
        }
    }
}

/// What can be typed at a position
#[derive(Clone, Copy)]
pub enum Slot {
    Nothing,
    Words(&'static [&'static str]),
    Groups,
    Tracks,
    Players,
    Permissions,
    /// Here and everywhere after it
    Contexts,
}

use Slot::{Contexts, Groups, Nothing, Permissions, Players, Tracks, Words};

const BOOLS: Slot = Words(&["true", "false"]);

pub struct Command {
    /// What is typed
    pub name: &'static str,
    /// The name in the help, if it is written in another way
    title: &'static str,
    /// The part of the language file in which the help is
    key: &'static str,
    /// Without `luckperms.` and `user.` or `group.` in front. Empty if only the commands below
    /// have one
    pub permission: &'static str,
    /// How the command is typed, for those right after `/lp`
    usage: &'static str,
    args: &'static [Arg],
    /// The lowest and the highest number of arguments
    count: (usize, usize),
    pub slots: &'static [Slot],
    pub children: &'static [Self],
}

const ANY: (usize, usize) = (0, usize::MAX);
const SOME: (usize, usize) = (1, usize::MAX);
const TWO: (usize, usize) = (2, usize::MAX);
const THREE: (usize, usize) = (3, usize::MAX);

const fn child(
    name: &'static str,
    key: &'static str,
    permission: &'static str,
    args: &'static [Arg],
    count: (usize, usize),
    slots: &'static [Slot],
) -> Command {
    Command {
        name,
        title: name,
        key,
        permission,
        usage: "",
        args,
        count,
        slots,
        children: &[],
    }
}

/// A command right after `/lp`
const fn main(title: &'static str, usage: &'static str, command: Command) -> Command {
    Command {
        title,
        usage,
        ..command
    }
}

const fn parent(name: &'static str, title: &'static str, children: &'static [Command]) -> Command {
    Command {
        title,
        children,
        ..child(name, name, "", &[], ANY, &[])
    }
}

const PERMISSION: Command = parent(
    "permission",
    "Permission",
    &[
        child(
            "info",
            "permission-info",
            "permission.info",
            &[may("page"), may("sort mode")],
            (0, 2),
            &[Nothing, SORT],
        ),
        child(
            "set",
            "permission-set",
            "permission.set",
            &[need("node"), may_as("value", "true|false"), CONTEXT],
            SOME,
            &[Permissions, BOOLS, Contexts],
        ),
        child(
            "unset",
            "permission-unset",
            "permission.unset",
            &[need("node"), CONTEXT],
            SOME,
            &[Permissions, Contexts],
        ),
        child(
            "settemp",
            "permission-settemp",
            "permission.settemp",
            &[
                need("node"),
                may_as("value", "true|false"),
                need("duration"),
                may("temporary modifier"),
                CONTEXT,
            ],
            TWO,
            &[Permissions, BOOLS, Nothing, Contexts],
        ),
        child(
            "unsettemp",
            "permission-unsettemp",
            "permission.unsettemp",
            &[need("node"), may("duration"), CONTEXT],
            SOME,
            &[Permissions, Contexts],
        ),
        child(
            "check",
            "permission-check",
            "permission.check",
            &[need("node")],
            SOME,
            &[Permissions],
        ),
        child(
            "clear",
            "permission-clear",
            "permission.clear",
            &[CONTEXT],
            ANY,
            &[Contexts],
        ),
    ],
);

const SORT: Slot = Words(&["priority", "!priority", "alphabetically", "!alphabetically"]);

const PARENT_INFO: Command = child(
    "info",
    "parent-info",
    "parent.info",
    &[may("page"), may("sort mode")],
    (0, 2),
    &[Nothing, SORT],
);
const PARENT_SET: Command = child(
    "set",
    "parent-set",
    "parent.set",
    &[need("group"), CONTEXT],
    SOME,
    &[Groups, Contexts],
);
const PARENT_ADD: Command = child(
    "add",
    "parent-add",
    "parent.add",
    &[need("group"), CONTEXT],
    SOME,
    &[Groups, Contexts],
);
const PARENT_REMOVE: Command = child(
    "remove",
    "parent-remove",
    "parent.remove",
    &[need("group"), CONTEXT],
    SOME,
    &[Groups, Contexts],
);
const PARENT_SET_TRACK: Command = child(
    "settrack",
    "parent-set-track",
    "parent.settrack",
    &[need("track"), need("group"), CONTEXT],
    TWO,
    &[Tracks, Groups, Contexts],
);
const PARENT_ADD_TEMP: Command = child(
    "addtemp",
    "parent-add-temp",
    "parent.addtemp",
    &[
        need("group"),
        need("duration"),
        may("temporary modifier"),
        CONTEXT,
    ],
    TWO,
    &[Groups, Nothing, Contexts],
);
const PARENT_REMOVE_TEMP: Command = child(
    "removetemp",
    "parent-remove-temp",
    "parent.removetemp",
    &[need("group"), may("duration"), CONTEXT],
    SOME,
    &[Groups, Contexts],
);
const PARENT_CLEAR: Command = child(
    "clear",
    "parent-clear",
    "parent.clear",
    &[CONTEXT],
    ANY,
    &[Contexts],
);
const PARENT_CLEAR_TRACK: Command = child(
    "cleartrack",
    "parent-clear-track",
    "parent.cleartrack",
    &[need("track"), CONTEXT],
    SOME,
    &[Tracks, Contexts],
);
const SWITCH_PRIMARY_GROUP: Command = child(
    "switchprimarygroup",
    "user-switchprimarygroup",
    "parent.switchprimarygroup",
    &[need("group")],
    (1, 1),
    &[Groups],
);

const USER_PARENT: Command = parent(
    "parent",
    "Parent",
    &[
        PARENT_INFO,
        PARENT_SET,
        PARENT_ADD,
        PARENT_REMOVE,
        PARENT_SET_TRACK,
        PARENT_ADD_TEMP,
        PARENT_REMOVE_TEMP,
        PARENT_CLEAR,
        PARENT_CLEAR_TRACK,
        SWITCH_PRIMARY_GROUP,
    ],
);
const GROUP_PARENT: Command = parent(
    "parent",
    "Parent",
    &[
        PARENT_INFO,
        PARENT_SET,
        PARENT_ADD,
        PARENT_REMOVE,
        PARENT_SET_TRACK,
        PARENT_ADD_TEMP,
        PARENT_REMOVE_TEMP,
        PARENT_CLEAR,
        PARENT_CLEAR_TRACK,
    ],
);

const META: Command = parent(
    "meta",
    "Meta",
    &[
        child("info", "meta-info", "meta.info", &[], ANY, &[]),
        child(
            "set",
            "meta-set",
            "meta.set",
            &[need("key"), need("value"), CONTEXT],
            TWO,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "unset",
            "meta-unset",
            "meta.unset",
            &[need("key"), CONTEXT],
            SOME,
            &[Nothing, Contexts],
        ),
        child(
            "settemp",
            "meta-settemp",
            "meta.settemp",
            &[need("key"), need("value"), need("duration"), CONTEXT],
            THREE,
            &[Nothing, Nothing, Nothing, Contexts],
        ),
        child(
            "unsettemp",
            "meta-unsettemp",
            "meta.unsettemp",
            &[need("key"), CONTEXT],
            SOME,
            &[Nothing, Contexts],
        ),
        child(
            "addprefix",
            "meta-addprefix",
            "meta.addprefix",
            &[need("priority"), need("prefix"), CONTEXT],
            TWO,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "addsuffix",
            "meta-addsuffix",
            "meta.addsuffix",
            &[need("priority"), need("suffix"), CONTEXT],
            TWO,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "setprefix",
            "meta-setprefix",
            "meta.setprefix",
            &[may("priority"), need("prefix"), CONTEXT],
            SOME,
            &[Nothing, Contexts],
        ),
        child(
            "setsuffix",
            "meta-setsuffix",
            "meta.setsuffix",
            &[may("priority"), need("suffix"), CONTEXT],
            SOME,
            &[Nothing, Contexts],
        ),
        child(
            "removeprefix",
            "meta-removeprefix",
            "meta.removeprefix",
            &[need("priority"), may("prefix"), CONTEXT],
            SOME,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "removesuffix",
            "meta-removesuffix",
            "meta.removesuffix",
            &[need("priority"), may("suffix"), CONTEXT],
            SOME,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "addtempprefix",
            "meta-addtemp-prefix",
            "meta.addtempprefix",
            &[need("priority"), need("prefix"), need("duration"), CONTEXT],
            THREE,
            &[Nothing, Nothing, Nothing, Contexts],
        ),
        child(
            "addtempsuffix",
            "meta-addtemp-suffix",
            "meta.addtempsuffix",
            &[need("priority"), need("suffix"), need("duration"), CONTEXT],
            THREE,
            &[Nothing, Nothing, Nothing, Contexts],
        ),
        child(
            "settempprefix",
            "meta-settemp-prefix",
            "meta.settempprefix",
            &[may("priority"), need("prefix"), need("duration"), CONTEXT],
            TWO,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "settempsuffix",
            "meta-settemp-suffix",
            "meta.settempsuffix",
            &[may("priority"), need("suffix"), need("duration"), CONTEXT],
            TWO,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "removetempprefix",
            "meta-removetemp-prefix",
            "meta.removetempprefix",
            &[need("priority"), may("prefix"), CONTEXT],
            SOME,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "removetempsuffix",
            "meta-removetemp-suffix",
            "meta.removetempsuffix",
            &[need("priority"), may("suffix"), CONTEXT],
            SOME,
            &[Nothing, Nothing, Contexts],
        ),
        child(
            "clear",
            "meta-clear",
            "meta.clear",
            &[may("type"), CONTEXT],
            ANY,
            &[
                Words(&["any", "chatmeta", "meta", "prefix", "suffix"]),
                Contexts,
            ],
        ),
    ],
);

const EDITOR: Command = child("editor", "holder-editor", "editor", &[], ANY, &[]);
const SHOW_TRACKS: Command = child(
    "showtracks",
    "holder-showtracks",
    "showtracks",
    &[],
    ANY,
    &[],
);
const CLEAR: Command = child(
    "clear",
    "holder-clear",
    "clear",
    &[CONTEXT],
    ANY,
    &[Contexts],
);

const USER: &[Command] = &[
    child("info", "user-info", "info", &[], ANY, &[]),
    PERMISSION,
    USER_PARENT,
    META,
    EDITOR,
    child(
        "promote",
        "user-promote",
        "promote",
        &[
            may("track"),
            CONTEXT,
            may_as("dont-add-to-first", "--dont-add-to-first"),
        ],
        ANY,
        &[Tracks, Contexts],
    ),
    child(
        "demote",
        "user-demote",
        "demote",
        &[
            may("track"),
            CONTEXT,
            may_as("dont-remove-from-first", "--dont-remove-from-first"),
        ],
        ANY,
        &[Tracks, Contexts],
    ),
    SHOW_TRACKS,
    CLEAR,
    child(
        "clone",
        "user-clone",
        "clone",
        &[need("user")],
        (1, 1),
        &[Players],
    ),
];

const GROUP: &[Command] = &[
    child("info", "group-info", "info", &[], ANY, &[]),
    PERMISSION,
    GROUP_PARENT,
    META,
    EDITOR,
    child(
        "listmembers",
        "group-listmembers",
        "listmembers",
        &[may("page"), CONTEXT],
        ANY,
        &[Nothing, Contexts],
    ),
    child(
        "setweight",
        "group-setweight",
        "setweight",
        &[need("weight")],
        (1, 1),
        &[],
    ),
    child(
        "setdisplayname",
        "group-set-display-name",
        "setdisplayname",
        &[need("name"), CONTEXT],
        SOME,
        &[Nothing, Contexts],
    ),
    SHOW_TRACKS,
    CLEAR,
    child(
        "rename",
        "group-rename",
        "rename",
        &[need("name")],
        (1, 2),
        &[Nothing, Words(&["--update-parent-lists"])],
    ),
    child(
        "clone",
        "group-clone",
        "clone",
        &[need("name")],
        (1, 1),
        &[],
    ),
];

const TRACK: &[Command] = &[
    child("info", "track-info", "info", &[], ANY, &[]),
    child("editor", "track-editor", "editor", &[], ANY, &[]),
    child(
        "append",
        "track-append",
        "append",
        &[need("group")],
        (1, 1),
        &[Groups],
    ),
    child(
        "insert",
        "track-insert",
        "insert",
        &[need("group"), need("position")],
        (2, 2),
        &[Groups],
    ),
    child(
        "remove",
        "track-remove",
        "remove",
        &[need("group")],
        (1, 1),
        &[Groups],
    ),
    child("clear", "track-clear", "clear", &[], ANY, &[]),
    child(
        "rename",
        "track-rename",
        "rename",
        &[need("name")],
        (1, 1),
        &[],
    ),
    child(
        "clone",
        "track-clone",
        "clone",
        &[need("name")],
        (1, 1),
        &[],
    ),
];

const LOG: &[Command] = &[
    child(
        "recent",
        "log-recent",
        "recent",
        &[may("user"), may("page")],
        (0, 2),
        &[Players],
    ),
    child(
        "search",
        "log-search",
        "search",
        &[need("query"), may("page")],
        SOME,
        &[],
    ),
    child(
        "notify",
        "log-notify",
        "notify",
        &[may_as("toggle", "on|off")],
        (0, 1),
        &[Words(&["on", "off"])],
    ),
    child(
        "userhistory",
        "log-user-history",
        "userhistory",
        &[need("user"), may("page")],
        (1, 2),
        &[Players],
    ),
    child(
        "grouphistory",
        "log-group-history",
        "grouphistory",
        &[need("group"), may("page")],
        (1, 2),
        &[Groups],
    ),
    child(
        "trackhistory",
        "log-track-history",
        "trackhistory",
        &[need("track"), may("page")],
        (1, 2),
        &[Tracks],
    ),
];

pub const MAIN: &[Command] = &[
    main("User", "user <user>", parent("user", "User", USER)),
    main("Group", "group <group>", parent("group", "Group", GROUP)),
    main("Track", "track <track>", parent("track", "Track", TRACK)),
    main("Log", "log", parent("log", "Log", LOG)),
    main("Sync", "sync", child("sync", "sync", "sync", &[], ANY, &[])),
    main("Info", "info", child("info", "info", "info", &[], ANY, &[])),
    main(
        "Editor",
        "editor [type]",
        child(
            "editor",
            "editor",
            "editor",
            &[may("type"), may("filter")],
            (0, 2),
            &[Words(&["all", "online", "users", "groups"]), Permissions],
        ),
    ),
    main(
        "Verbose",
        "verbose <on|record|off|upload> [filter]",
        child(
            "verbose",
            "verbose",
            "verbose",
            &[
                need_as("action", "on|record|off|upload|command"),
                may("filter"),
                may_as("commandas", "<me|player> <command>"),
            ],
            SOME,
            &[Words(&[
                "on", "record", "off", "upload", "paste", "command",
            ])],
        ),
    ),
    main(
        "Tree",
        "tree [scope] [player]",
        child(
            "tree",
            "tree",
            "tree",
            &[may("scope"), may("player")],
            ANY,
            &[Permissions, Players],
        ),
    ),
    main(
        "Search",
        "search <permission>",
        child(
            "search",
            "search",
            "search",
            &[need("permission"), may("page")],
            (1, 3),
            &[Permissions],
        ),
    ),
    main(
        "NetworkSync",
        "networksync",
        child("networksync", "network-sync", "sync", &[], ANY, &[]),
    ),
    main(
        "Import",
        "import <file>",
        child(
            "import",
            "import",
            "import",
            &[
                need("file"),
                may_as("replace", "--replace"),
                may_as("upload", "--upload"),
            ],
            (1, 3),
            &[],
        ),
    ),
    main(
        "Export",
        "export <file>",
        child(
            "export",
            "export",
            "export",
            &[
                need("file"),
                may_as("without-users", "--without-users"),
                may_as("without-groups", "--without-groups"),
                may_as("upload", "--upload"),
            ],
            ANY,
            &[],
        ),
    ),
    main(
        "ReloadConfig",
        "reloadconfig",
        child(
            "reloadconfig",
            "reload-config",
            "reloadconfig",
            &[],
            ANY,
            &[],
        ),
    ),
    main(
        "BulkUpdate",
        "bulkupdate",
        child(
            "bulkupdate",
            "bulk-update",
            "bulkupdate",
            &[
                need("data type"),
                need("action"),
                may("action field"),
                may("action value"),
                may("constraint..."),
            ],
            ANY,
            &[],
        ),
    ),
    main(
        "Translations",
        "translations",
        child(
            "translations",
            "translations",
            "translations",
            &[may("install")],
            (0, 1),
            &[Words(&["install"])],
        ),
    ),
    main(
        "ApplyEdits",
        "applyedits <code>",
        child(
            "applyedits",
            "apply-edits",
            "applyedits",
            &[need("code")],
            (1, 2),
            &[],
        ),
    ),
    main(
        "TrustEditor",
        "trusteditor <id>",
        child(
            "trusteditor",
            "trust-editor",
            "trusteditor",
            &[need("id")],
            (1, 1),
            &[],
        ),
    ),
    main(
        "CreateGroup",
        "creategroup <group>",
        child(
            "creategroup",
            "create-group",
            "creategroup",
            &[
                need("name"),
                may("weight"),
                may_as("display-name", "displayname"),
            ],
            (1, 3),
            &[],
        ),
    ),
    main(
        "DeleteGroup",
        "deletegroup <group>",
        child(
            "deletegroup",
            "delete-group",
            "deletegroup",
            &[need("name")],
            (1, 2),
            &[Groups, Words(&["--update-parent-lists"])],
        ),
    ),
    main(
        "ListGroups",
        "listgroups",
        child(
            "listgroups",
            "list-groups",
            "listgroups",
            &[may("page")],
            (0, 1),
            &[],
        ),
    ),
    main(
        "CreateTrack",
        "createtrack <track>",
        child(
            "createtrack",
            "create-track",
            "createtrack",
            &[need("name")],
            (1, 1),
            &[],
        ),
    ),
    main(
        "DeleteTrack",
        "deletetrack <track>",
        child(
            "deletetrack",
            "delete-track",
            "deletetrack",
            &[need("name")],
            (1, 1),
            &[Tracks],
        ),
    ),
    main(
        "ListTracks",
        "listtracks",
        child("listtracks", "list-tracks", "listtracks", &[], ANY, &[]),
    ),
];

impl Command {
    pub fn find(list: &'static [Self], name: &str) -> Option<&'static Self> {
        list.iter()
            .find(|command| command.name.eq_ignore_ascii_case(name))
    }

    /// Commands that only the website needs are not in the list
    pub fn is_shown(&self) -> bool {
        !matches!(self.name, "applyedits" | "trusteditor")
    }

    /// Whether a target comes before the next command, as in `/lp user NAME info`
    pub fn has_target(&self) -> bool {
        matches!(self.name, "user" | "group" | "track") && !self.usage.is_empty()
    }

    pub fn takes(&self, arguments: usize) -> bool {
        (self.count.0..=self.count.1).contains(&arguments)
    }

    /// The part of permissions that everything below this command starts with
    pub fn scope(&self) -> String {
        if self.children.is_empty() {
            String::new()
        } else {
            format!("{}.", self.name)
        }
    }

    /// `luckperms.user.permission.set`. `scope` is `user.`, `group.`, `track.`, `log.` or empty
    pub fn permission(&self, scope: &str) -> String {
        format!("luckperms.{scope}{}", self.permission)
    }

    /// All permissions of this command and those below it
    pub fn permissions(&self, scope: &str) -> Vec<String> {
        if self.children.is_empty() {
            return vec![self.permission(scope)];
        }
        self.children
            .iter()
            .flat_map(|child| child.permissions(scope))
            .collect()
    }

    pub fn usage(&self, label: &str) -> String {
        format!("/{label} {}", self.usage)
    }

    /// The help of a command that has commands below it. `usage` is what comes before them
    pub fn list(&self, usage: &str, may: impl Fn(&Self) -> bool) -> Option<Vec<Text>> {
        let lines: Vec<Text> = self
            .children
            .iter()
            .filter(|child| may(child))
            .map(Self::line)
            .collect();
        (!lines.is_empty()).then(|| {
            let header = messages::main_command_usage_header(self.title, usage);
            std::iter::once(header).chain(lines).collect()
        })
    }

    /// One line of that help
    fn line(&self) -> Text {
        let line = empty()
            .append(text(">").color(DARK_AQUA))
            .append(text(" "))
            .append(text(self.name).color(GREEN));
        if self.args.is_empty() {
            return line;
        }
        line.append(text(" - ").color(DARK_AQUA))
            .append(join(self.args.iter().map(Arg::pretty), " "))
    }

    /// One line of the help of `/lp`
    pub fn main_line(&self, label: &str) -> Text {
        let usage = self.usage(label);
        empty()
            .append(text(">").color(DARK_AQUA))
            .append(text(" "))
            .append(text(&usage).color(GREEN))
            .suggest_command(usage)
    }

    /// What the command does and what each argument means
    pub fn details(&self) -> Vec<Text> {
        let description = tr(format!("usage.{}.description", self.key));
        let mut out = vec![messages::command_usage_detailed_header(
            self.title,
            description,
        )];
        if !self.args.is_empty() {
            out.push(messages::command_usage_detailed_args_header());
        }
        for arg in self.args {
            let name = arg.name.trim_end_matches('.').replace(' ', "-");
            let description = tr(format!("usage.{}.argument.{name}", self.key));
            out.push(messages::command_usage_detailed_arg(
                arg.pretty(),
                description,
            ));
        }
        out
    }
}

/// Permissions that belong to no command of their own
const MORE: [&str; 2] = ["luckperms.autoop", "luckperms.verbose.command.others"];

/// Every permission of puffperms itself
pub fn permissions() -> &'static BTreeSet<String> {
    static ALL: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
        MAIN.iter()
            .flat_map(|command| command.permissions(&command.scope()))
            .collect()
    });
    &ALL
}

/// The same with those that belong to no command
pub fn all_permissions() -> impl Iterator<Item = String> {
    permissions().iter().cloned().chain(MORE.map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::text::has_key;

    fn walk(command: &Command, visit: &mut impl FnMut(&Command)) {
        visit(command);
        for child in command.children {
            walk(child, visit);
        }
    }

    #[test]
    fn every_command_has_help() {
        let mut commands = 0;
        for main in MAIN {
            walk(main, &mut |command| {
                commands += 1;
                let key = command.key;
                assert!(has_key(&format!("usage.{key}.description")), "{key}");
                for arg in command.args {
                    let name = arg.name.trim_end_matches('.').replace(' ', "-");
                    assert!(
                        has_key(&format!("usage.{key}.argument.{name}")),
                        "{key} {name}"
                    );
                }
                let needed = command.args.iter().filter(|arg| arg.required).count();
                assert!(command.count.0 <= needed + 1, "{key}");
            });
        }
        // 24 at the top, 45 for users, 46 for groups, 8 for tracks and 6 for the log
        assert_eq!(commands, 129);
    }

    #[test]
    fn permissions_are_those_of_luckperms() {
        let all = permissions();
        for name in [
            "user.permission.set",
            "group.parent.settrack",
            "user.parent.switchprimarygroup",
            "group.setweight",
            "track.append",
            "log.userhistory",
            "editor",
            "sync",
            "creategroup",
        ] {
            assert!(all.contains(&format!("luckperms.{name}")), "{name}");
        }
        assert!(!all.contains("luckperms.group.parent.switchprimarygroup"));
        assert!(!all.contains("luckperms."));
    }
}
