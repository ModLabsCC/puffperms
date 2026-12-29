//! Reads `config.yml`. The names of the settings are those of LuckPerms.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::context::{ContextSet, SatisfyMode, scalar};
use super::holder::TemporaryMerge;

/// The file that a new server gets
pub const DEFAULT_CONFIG: &str = include_str!("../config.yml");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Traversal {
    BreadthFirst,
    #[default]
    DepthFirstPreOrder,
    DepthFirstPostOrder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrimaryGroupCalculation {
    Stored,
    #[default]
    ParentsByWeight,
    AllParentsByWeight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MetaSelection {
    #[default]
    Inheritance,
    HighestNumber,
    LowestNumber,
}

impl MetaSelection {
    fn parse(value: &str) -> Option<Self> {
        Some(match value.to_lowercase().replace('_', "-").as_str() {
            "inheritance" => Self::Inheritance,
            "highest-number" => Self::HighestNumber,
            "lowest-number" => Self::LowestNumber,
            _ => return None,
        })
    }
}

/// Which of the values with the same text stay in a stacked prefix
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Duplicates {
    RetainAll,
    #[default]
    FirstOnly,
    LastOnly,
}

/// How several prefixes or suffixes become one
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaStack {
    pub format: Vec<String>,
    pub duplicates: Duplicates,
    pub start: String,
    pub middle: String,
    pub end: String,
}

impl Default for MetaStack {
    fn default() -> Self {
        Self {
            format: vec!["highest".to_owned()],
            duplicates: Duplicates::default(),
            start: String::new(),
            middle: " ".to_owned(),
            end: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Database {
    pub address: String,
    pub database: String,
    pub username: String,
    pub password: String,
    pub table_prefix: String,
    pub collection_prefix: String,
    pub connection_uri: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Broker {
    pub address: String,
    pub username: String,
    pub password: String,
    pub token: String,
}

/// Everything from `config.yml`, ready to use
#[derive(Clone, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "they are switches in a file")]
pub struct Config {
    /// None means that puffperms finds the name by itself, `global` means no name at all
    pub server: Option<String>,
    pub sync_minutes: u64,
    pub include_global: bool,
    pub include_global_world: bool,
    pub apply_global_groups: bool,
    pub apply_global_world_groups: bool,
    pub satisfy_mode: SatisfyMode,
    pub disabled_contexts: BTreeSet<String>,
    pub world_rewrite: BTreeMap<String, String>,
    pub allow_invalid_usernames: bool,
    pub skip_bulkupdate_confirmation: bool,
    pub disable_bulkupdate: bool,
    pub debug_logins: bool,
    pub cancel_failed_logins: bool,
    pub update_client_command_list: bool,
    pub resolve_command_selectors: bool,
    pub temporary_add_behaviour: TemporaryMerge,
    pub primary_group_calculation: PrimaryGroupCalculation,
    pub prevent_primary_group_removal: bool,
    pub argument_based_command_permissions: bool,
    pub require_sender_group_membership: bool,
    pub read_only_players: bool,
    pub read_only_console: bool,
    pub disable_commands_players: bool,
    pub disable_commands_console: bool,
    pub apply_wildcards: bool,
    pub apply_sponge_wildcards: bool,
    pub apply_regex: bool,
    pub apply_shorthand: bool,
    pub inheritance_traversal: Traversal,
    pub post_traversal_sort: bool,
    pub meta_selection_default: MetaSelection,
    pub meta_selection: BTreeMap<String, MetaSelection>,
    pub group_weights: BTreeMap<String, i32>,
    pub group_name_rewrites: BTreeMap<String, String>,
    pub prefix_stack: MetaStack,
    pub suffix_stack: MetaStack,
    pub log_notify: bool,
    pub log_notify_filtered: Vec<String>,
    pub auto_op: bool,
    pub enable_ops: bool,
    pub commands_allow_op: bool,
    pub commands_rate_limit: bool,
    pub storage_method: String,
    pub split_storage: Option<BTreeMap<String, String>>,
    pub database: Database,
    pub watch_files: bool,
    pub messaging_service: String,
    pub auto_push_updates: bool,
    pub push_log_entries: bool,
    pub broadcast_received_log_entries: bool,
    pub redis: Broker,
    pub nats: Broker,
    pub chat_format: Option<String>,
    pub auto_install_translations: bool,
    pub bytebin_url: String,
    pub bytesocks_url: String,
    pub editor_url: String,
    pub verbose_url: String,
    pub tree_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Self::from_value(&Value::Null)
    }
}

struct Reader<'a>(&'a Value);

impl Reader<'_> {
    fn get(&self, path: &str) -> Option<&Value> {
        path.split('.')
            .try_fold(self.0, |value, part| value.get(part))
            .filter(|value| !value.is_null())
    }

    fn bool(&self, path: &str, default: bool) -> bool {
        self.get(path).map_or(default, |value| match value {
            Value::Bool(on) => *on,
            other => match scalar(other).to_lowercase().as_str() {
                "true" | "yes" | "on" => true,
                "false" | "no" | "off" => false,
                _ => default,
            },
        })
    }

    fn string(&self, path: &str, default: &str) -> String {
        self.get(path)
            .filter(|value| !value.is_object() && !value.is_array())
            .map_or_else(|| default.to_owned(), scalar)
    }

    fn list(&self, path: &str) -> Option<Vec<String>> {
        Some(self.get(path)?.as_array()?.iter().map(scalar).collect())
    }

    fn map(&self, path: &str) -> BTreeMap<String, String> {
        let value = self.get(path);
        // LuckPerms writes some of these as lists of single pairs
        let entries: Vec<&Value> = match value {
            Some(Value::Array(entries)) => entries.iter().collect(),
            Some(map) => vec![map],
            None => Vec::new(),
        };
        entries
            .into_iter()
            .filter_map(Value::as_object)
            .flatten()
            .map(|(key, value)| (key.clone(), scalar(value)))
            .collect()
    }

    fn stack(&self, kind: &str) -> MetaStack {
        let path = |name: &str| format!("meta-formatting.{kind}.{name}");
        let default = MetaStack::default();
        let duplicates = self.string(&path("duplicates"), "first-only");
        MetaStack {
            format: self.list(&path("format")).unwrap_or(default.format),
            duplicates: match duplicates.replace('_', "-").as_str() {
                "retain-all" => Duplicates::RetainAll,
                "last-only" => Duplicates::LastOnly,
                _ => Duplicates::FirstOnly,
            },
            start: self.string(&path("start-spacer"), &default.start),
            middle: self.string(&path("middle-spacer"), &default.middle),
            end: self.string(&path("end-spacer"), &default.end),
        }
    }

    fn broker(&self, name: &str, address: &str) -> Broker {
        Broker {
            address: self.string(&format!("{name}.address"), address),
            username: self.string(&format!("{name}.username"), ""),
            password: self.string(&format!("{name}.password"), ""),
            token: self.string(&format!("{name}.token"), ""),
        }
    }
}

impl Config {
    pub fn parse(yaml: &str) -> Result<Self, String> {
        let value: Value = serde_yaml_ng::from_str(yaml).map_err(|error| error.to_string())?;
        Ok(Self::from_value(&value))
    }

    fn from_value(value: &Value) -> Self {
        let r = Reader(value);
        let lower = |path: &str, default: &str| r.string(path, default).trim().to_lowercase();
        let url = |path: &str, default: &str| {
            let url = r.string(path, default);
            if url.ends_with('/') || url.is_empty() {
                url
            } else {
                url + "/"
            }
        };
        let auto_op = r.bool("auto-op", false);
        Self {
            server: Some(lower("server", "auto"))
                .filter(|server| !matches!(server.as_str(), "auto" | "")),
            sync_minutes: r.string("sync-minutes", "-1").parse().unwrap_or(0),
            include_global: r.bool("include-global", true),
            include_global_world: r.bool("include-global-world", true),
            apply_global_groups: r.bool("apply-global-groups", true),
            apply_global_world_groups: r.bool("apply-global-world-groups", true),
            satisfy_mode: match lower("context-satisfy-mode", "").as_str() {
                "all-values-per-key" => SatisfyMode::AllValuesPerKey,
                _ => SatisfyMode::AtLeastOneValuePerKey,
            },
            disabled_contexts: r
                .list("disabled-contexts")
                .unwrap_or_default()
                .iter()
                .map(|key| key.to_lowercase())
                .collect(),
            world_rewrite: r
                .map("world-rewrite")
                .into_iter()
                .map(|(from, to)| (from.to_lowercase(), to.to_lowercase()))
                .collect(),
            allow_invalid_usernames: r.bool("allow-invalid-usernames", false),
            skip_bulkupdate_confirmation: r.bool("skip-bulkupdate-confirmation", false),
            disable_bulkupdate: r.bool("disable-bulkupdate", false),
            debug_logins: r.bool("debug-logins", false),
            cancel_failed_logins: r.bool("cancel-failed-logins", true),
            update_client_command_list: r.bool("update-client-command-list", true),
            resolve_command_selectors: r.bool("resolve-command-selectors", true),
            temporary_add_behaviour: match lower("temporary-add-behaviour", "deny").as_str() {
                "accumulate" => TemporaryMerge::AddToExisting,
                "replace" => TemporaryMerge::ReplaceIfLonger,
                _ => TemporaryMerge::None,
            },
            primary_group_calculation: match lower("primary-group-calculation", "").as_str() {
                "stored" => PrimaryGroupCalculation::Stored,
                "all-parents-by-weight" => PrimaryGroupCalculation::AllParentsByWeight,
                _ => PrimaryGroupCalculation::ParentsByWeight,
            },
            prevent_primary_group_removal: r.bool("prevent-primary-group-removal", false),
            argument_based_command_permissions: r.bool("argument-based-command-permissions", false),
            require_sender_group_membership: r
                .bool("require-sender-group-membership-to-modify", false),
            read_only_players: r.bool("commands-read-only-mode.players", false),
            read_only_console: r.bool("commands-read-only-mode.console", false),
            disable_commands_players: r.bool("disable-luckperms-commands.players", false),
            disable_commands_console: r.bool("disable-luckperms-commands.console", false),
            apply_wildcards: r.bool("apply-wildcards", true),
            apply_sponge_wildcards: r.bool("apply-sponge-implicit-wildcards", false),
            apply_regex: r.bool("apply-regex", true),
            apply_shorthand: r.bool("apply-shorthand", true),
            inheritance_traversal: match lower("inheritance-traversal-algorithm", "").as_str() {
                "breadth-first" => Traversal::BreadthFirst,
                "depth-first-post-order" => Traversal::DepthFirstPostOrder,
                _ => Traversal::DepthFirstPreOrder,
            },
            post_traversal_sort: r.bool("post-traversal-inheritance-sort", false),
            meta_selection_default: MetaSelection::parse(
                &r.string("meta-value-selection-default", "inheritance"),
            )
            .unwrap_or_default(),
            meta_selection: r
                .map("meta-value-selection")
                .into_iter()
                .filter_map(|(key, value)| Some((key, MetaSelection::parse(&value)?)))
                .collect(),
            group_weights: r
                .map("group-weight")
                .into_iter()
                .map(|(group, weight)| (group.to_lowercase(), weight.parse().unwrap_or(0)))
                .collect(),
            group_name_rewrites: r.map("group-name-rewrite"),
            prefix_stack: r.stack("prefix"),
            suffix_stack: r.stack("suffix"),
            log_notify: r.bool("log-notify", true),
            log_notify_filtered: r
                .list("log-notify-filtered-descriptions")
                .unwrap_or_default(),
            auto_op,
            enable_ops: !auto_op && r.bool("enable-ops", true),
            commands_allow_op: r.bool("commands-allow-op", true),
            commands_rate_limit: r.bool("commands-rate-limit", true),
            storage_method: lower("storage-method", "auto"),
            split_storage: r
                .bool("split-storage.enabled", false)
                .then(|| r.map("split-storage.methods")),
            database: Database {
                address: r.string("data.address", "localhost"),
                database: r.string("data.database", "minecraft"),
                username: r.string("data.username", "root"),
                password: r.string("data.password", ""),
                table_prefix: r.string("data.table-prefix", "luckperms_"),
                collection_prefix: r.string("data.mongodb-collection-prefix", ""),
                connection_uri: r.string("data.mongodb-connection-uri", ""),
            },
            watch_files: r.bool("watch-files", true),
            messaging_service: lower("messaging-service", "auto"),
            auto_push_updates: r.bool("auto-push-updates", true),
            push_log_entries: r.bool("push-log-entries", true),
            broadcast_received_log_entries: r.bool("broadcast-received-log-entries", true),
            redis: r.broker("redis", "127.0.0.1:6379"),
            nats: r.broker("nats", "127.0.0.1:4222"),
            chat_format: r
                .bool("chat-formatter.enabled", false)
                .then(|| r.string("chat-formatter.message-format", CHAT_FORMAT)),
            auto_install_translations: r.bool("auto-install-translations", true),
            bytebin_url: url("bytebin-url", "https://usercontent.luckperms.net/"),
            bytesocks_url: url("bytesocks-url", "https://usersockets.luckperms.net/"),
            editor_url: url("web-editor-url", "https://luckperms.net/editor/"),
            verbose_url: url("verbose-viewer-url", "https://luckperms.net/verbose/"),
            tree_url: url("tree-viewer-url", "https://luckperms.net/treeview/"),
        }
    }
}

const CHAT_FORMAT: &str = "<prefix><name><suffix><reset>: <message>";

/// `contexts.json`: contexts that this server always has, and those that commands use if you do
/// not name one
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextsFile {
    pub fixed: ContextSet,
    pub default: ContextSet,
}

impl ContextsFile {
    pub const DEFAULT: &'static str =
        "{\n  \"static-contexts\": {},\n  \"default-contexts\": {}\n}\n";

    pub fn parse(json: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
        let read = |key: &str| {
            value
                .get(key)
                .map(ContextSet::from_json)
                .unwrap_or_default()
        };
        Ok(Self {
            fixed: read("static-contexts"),
            default: read("default-contexts"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_for_new_servers_has_the_defaults() {
        assert_eq!(Config::parse(DEFAULT_CONFIG).unwrap(), Config::default());
    }

    #[test]
    fn a_config_of_luckperms_can_be_used() {
        let config = Config::parse(
            "server: Lobby\nstorage-method: h2\ntemporary-add-behaviour: accumulate\n\
             group-weight:\n  - admin: 10\nmeta-formatting:\n  prefix:\n    format:\n      \
             - \"highest_own\"\n      - \"highest_on_track_staff\"\n    duplicates: last-only\n    \
             start-spacer: \"[\"\n    middle-spacer: \"|\"\n    end-spacer: \"]\"\n",
        )
        .unwrap();
        assert_eq!(config.server.as_deref(), Some("lobby"));
        assert_eq!(config.group_weights["admin"], 10);
        assert_eq!(
            config.temporary_add_behaviour,
            TemporaryMerge::AddToExisting
        );
        assert_eq!(config.prefix_stack.format.len(), 2);
        assert_eq!(config.prefix_stack.duplicates, Duplicates::LastOnly);
        assert_eq!(config.suffix_stack, MetaStack::default());
    }
}
