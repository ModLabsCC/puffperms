//! A single permission, parent, prefix, suffix or meta value.

use std::cmp::Ordering;

use serde_json::{Map, Value, json};

use super::context::{ContextSet, scalar};

pub const MAX_PERMISSION_LENGTH: usize = 200;
pub const MAX_NAME_LENGTH: usize = 36;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HolderType {
    User,
    Group,
}

impl HolderType {
    pub fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Group => "group",
        }
    }
}

impl std::fmt::Display for HolderType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Whom a node was set on
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    pub kind: HolderType,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatMetaType {
    Prefix,
    Suffix,
}

impl ChatMetaType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
            Self::Suffix => "suffix",
        }
    }
}

impl std::fmt::Display for ChatMetaType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Permission,
    Regex(String),
    Inheritance(String),
    Prefix(i32, String),
    Suffix(i32, String),
    Meta(String, String),
    Weight(i32),
    DisplayName(String),
}

impl NodeKind {
    fn order(&self) -> u8 {
        match self {
            Self::Permission => 0,
            Self::Regex(_) => 1,
            Self::Inheritance(_) => 2,
            Self::Prefix(..) => 3,
            Self::Suffix(..) => 4,
            Self::Meta(..) => 5,
            Self::Weight(_) => 6,
            Self::DisplayName(_) => 7,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Regex(_) => "regex_permission",
            Self::Inheritance(_) => "inheritance",
            Self::Prefix(..) => "prefix",
            Self::Suffix(..) => "suffix",
            Self::Meta(..) => "meta",
            Self::Weight(_) => "weight",
            Self::DisplayName(_) => "display_name",
        }
    }

    fn parse(key: &str) -> Self {
        let lower = key.to_lowercase();
        let rest = |marker: &str| {
            lower
                .starts_with(marker)
                .then(|| key.get(marker.len()..))
                .flatten()
        };
        if let Some(group) = rest("group.")
            && valid_group_name(group)
        {
            return Self::Inheritance(group.to_lowercase());
        }
        for (marker, make) in [
            ("prefix.", Self::Prefix as fn(i32, String) -> Self),
            ("suffix.", Self::Suffix),
        ] {
            if let Some((priority, value)) = rest(marker).and_then(split_in_two)
                && let Ok(priority) = priority.parse()
            {
                return make(priority, unescape(value));
            }
        }
        if let Some((name, value)) = rest("meta.").and_then(split_in_two)
            && !name.is_empty()
        {
            return Self::Meta(unescape(name).to_lowercase(), unescape(value));
        }
        if let Some(weight) = rest("weight.").and_then(|weight| weight.parse().ok()) {
            return Self::Weight(weight);
        }
        if let Some(name) = rest("displayname.")
            && !name.is_empty()
        {
            return Self::DisplayName(unescape(name));
        }
        if let Some(pattern) = key.strip_prefix("r=").or_else(|| key.strip_prefix("R="))
            && !pattern.is_empty()
        {
            return Self::Regex(pattern.to_owned());
        }
        Self::Permission
    }

    fn key(&self) -> Option<String> {
        Some(match self {
            Self::Permission => return None,
            Self::Regex(pattern) => format!("r={pattern}"),
            Self::Inheritance(group) => format!("group.{group}"),
            Self::Prefix(priority, value) => format!("prefix.{priority}.{}", escape(value)),
            Self::Suffix(priority, value) => format!("suffix.{priority}.{}", escape(value)),
            Self::Meta(name, value) => {
                format!("meta.{}.{}", escape(name).to_lowercase(), escape(value))
            }
            Self::Weight(weight) => format!("weight.{weight}"),
            Self::DisplayName(name) => format!("displayname.{}", escape(name)),
        })
    }
}

/// Splits at the first dot without a backslash before it
fn split_in_two(input: &str) -> Option<(&str, &str)> {
    let bytes = input.as_bytes();
    (0..bytes.len())
        .find(|&i| bytes[i] == b'.' && (i == 0 || bytes[i - 1] != b'\\'))
        .map(|i| (&input[..i], &input[i + 1..]))
}

fn escape(input: &str) -> String {
    input.replace('.', "\\.")
}

fn unescape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('.' | '/' | '-' | '$')) {
            continue;
        }
        out.push(c);
    }
    out
}

pub fn valid_group_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME_LENGTH && !name.contains(' ')
}

pub fn valid_permission(key: &str) -> bool {
    !key.is_empty() && key.chars().count() <= MAX_PERMISSION_LENGTH
}

/// How exactly two nodes have to match
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Equality {
    IgnoreExpiryTime,
    IgnoreExpiryTimeAndValue,
    IgnoreValueOrIfTemporary,
}

#[derive(Clone, Debug, Eq)]
pub struct Node {
    key: String,
    kind: NodeKind,
    pub value: bool,
    /// Seconds since 1970, none for permanent nodes
    pub expiry: Option<i64>,
    pub contexts: ContextSet,
    /// Filled in while the nodes of a holder are put together
    pub origin: Option<Origin>,
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.value == other.value
            && self.expiry == other.expiry
            && self.contexts == other.contexts
    }
}

impl std::hash::Hash for Node {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key.hash(state);
        self.value.hash(state);
        self.expiry.hash(state);
        self.contexts.hash(state);
    }
}

impl From<NodeKind> for Node {
    fn from(kind: NodeKind) -> Self {
        Self {
            key: kind.key().unwrap_or_default(),
            kind,
            value: true,
            expiry: None,
            contexts: ContextSet::default(),
            origin: None,
        }
    }
}

impl Node {
    /// Reads a key such as `some.permission`, `group.admin` or `prefix.100.&c[Admin]`
    pub fn new(key: &str) -> Self {
        let kind = NodeKind::parse(key);
        Self {
            key: kind.key().unwrap_or_else(|| key.to_owned()),
            ..Self::from(kind)
        }
    }

    pub fn parent(group: &str) -> Self {
        Self::from(NodeKind::Inheritance(group.to_lowercase()))
    }

    pub fn meta(name: &str, value: &str) -> Self {
        Self::from(NodeKind::Meta(name.to_lowercase(), value.to_owned()))
    }

    pub fn chat_meta(kind: ChatMetaType, priority: i32, value: &str) -> Self {
        Self::from(match kind {
            ChatMetaType::Prefix => NodeKind::Prefix(priority, value.to_owned()),
            ChatMetaType::Suffix => NodeKind::Suffix(priority, value.to_owned()),
        })
    }

    #[must_use]
    pub fn value(mut self, value: bool) -> Self {
        self.value = value;
        self
    }

    #[must_use]
    pub fn expiry(mut self, expiry: Option<i64>) -> Self {
        self.expiry = expiry.filter(|&expiry| expiry > 0);
        self
    }

    #[must_use]
    pub fn contexts(mut self, contexts: ContextSet) -> Self {
        self.contexts = contexts;
        self
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }

    pub fn group_name(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Inheritance(group) => Some(group),
            _ => None,
        }
    }

    /// Kind, priority and text of a prefix or suffix
    pub fn as_chat_meta(&self) -> Option<(ChatMetaType, i32, &str)> {
        match &self.kind {
            NodeKind::Prefix(priority, value) => Some((ChatMetaType::Prefix, *priority, value)),
            NodeKind::Suffix(priority, value) => Some((ChatMetaType::Suffix, *priority, value)),
            _ => None,
        }
    }

    pub fn as_meta(&self) -> Option<(&str, &str)> {
        match &self.kind {
            NodeKind::Meta(name, value) => Some((name, value)),
            _ => None,
        }
    }

    pub fn is_meta_or_chat_meta(&self) -> bool {
        matches!(
            self.kind,
            NodeKind::Meta(..) | NodeKind::Prefix(..) | NodeKind::Suffix(..)
        )
    }

    pub fn is_permission(&self) -> bool {
        matches!(self.kind, NodeKind::Permission)
    }

    pub fn origin_name(&self) -> &str {
        self.origin.as_ref().map_or("?", |origin| &origin.name)
    }

    pub fn is_temporary(&self) -> bool {
        self.expiry.is_some()
    }

    pub fn has_expired(&self, now: i64) -> bool {
        self.expiry.is_some_and(|expiry| expiry <= now)
    }

    pub fn seconds_left(&self, now: i64) -> i64 {
        self.expiry.map_or(0, |expiry| (expiry - now).max(0))
    }

    fn wildcard_level(&self) -> Option<usize> {
        let wildcard = self.is_permission()
            && (self.key == "*"
                || self.key == "'*'"
                || self.key.ends_with(".*") && self.key.len() > 2);
        wildcard.then(|| self.key.matches('.').count())
    }

    pub fn is_wildcard(&self) -> bool {
        self.wildcard_level().is_some()
    }

    pub fn matches(&self, other: &Self, equality: Equality) -> bool {
        let same = self.key == other.key && self.contexts == other.contexts;
        same && match equality {
            Equality::IgnoreExpiryTime => {
                self.value == other.value && self.is_temporary() == other.is_temporary()
            }
            Equality::IgnoreExpiryTimeAndValue => self.is_temporary() == other.is_temporary(),
            Equality::IgnoreValueOrIfTemporary => true,
        }
    }

    /// The order in which nodes win. The first one counts
    pub fn compare(&self, other: &Self) -> Ordering {
        self.kind
            .order()
            .cmp(&other.kind.order())
            .then_with(|| other.is_temporary().cmp(&self.is_temporary()))
            .then_with(|| other.is_wildcard().cmp(&self.is_wildcard()))
            .then_with(|| self.expiry.cmp(&other.expiry))
            .then_with(|| other.wildcard_level().cmp(&self.wildcard_level()))
            .then_with(|| self.key.cmp(&other.key))
            .then_with(|| self.value.cmp(&other.value))
    }

    /// Like [`compare`](Self::compare), but more exact contexts come first
    pub fn compare_with_context(&self, other: &Self) -> Ordering {
        other
            .contexts
            .compare(&self.contexts)
            .then_with(|| self.compare(other))
    }

    /// The JSON that the web editor and exports use
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("type".into(), json!(self.kind.name()));
        out.insert("key".into(), json!(self.key));
        out.insert("value".into(), json!(self.value));
        if let Some(expiry) = self.expiry {
            out.insert("expiry".into(), json!(expiry));
        }
        if !self.contexts.is_empty() {
            out.insert("context".into(), self.contexts.to_json());
        }
        Value::Object(out)
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let key = value.get("key").map(scalar).filter(|key| !key.is_empty())?;
        let on = match value.get("value") {
            Some(Value::Bool(on)) => *on,
            Some(Value::String(on)) => on == "true",
            _ => true,
        };
        Some(
            Self::new(&key)
                .value(on)
                .expiry(value.get("expiry").and_then(Value::as_i64))
                .contexts(
                    value
                        .get("context")
                        .map(ContextSet::from_json)
                        .unwrap_or_default(),
                ),
        )
    }

    pub fn list_from_json(value: &Value) -> Vec<Self> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Self::from_json)
            .collect()
    }

    /// The command that takes this node away again
    pub fn undo_command(&self, holder: &str, kind: HolderType, explicit_global: bool) -> String {
        let quoted = |value: &str| {
            if value.is_empty() || value.contains(' ') {
                format!("\"{value}\"")
            } else {
                value.to_owned()
            }
        };
        let temp = if self.is_temporary() { "temp" } else { "" };
        let action = match &self.kind {
            NodeKind::Inheritance(group) => format!("parent remove{temp} {group}"),
            NodeKind::Prefix(priority, value) if self.value => {
                format!("meta remove{temp}prefix {priority} {}", quoted(value))
            }
            NodeKind::Suffix(priority, value) if self.value => {
                format!("meta remove{temp}suffix {priority} {}", quoted(value))
            }
            NodeKind::Meta(name, _) if self.value => format!("meta unset{temp} {}", quoted(name)),
            _ => format!("permission unset{temp} {}", quoted(&self.key)),
        };
        let mut out = format!("{} {holder} {action}", kind.name());
        for (key, value) in self.contexts.iter() {
            out.push_str(&format!(" {key}={value}"));
        }
        if self.contexts.is_empty() && explicit_global {
            out.push_str(" global");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_the_right_kind() {
        assert_eq!(
            *Node::new("group.Admin").kind(),
            NodeKind::Inheritance("admin".into())
        );
        assert_eq!(
            *Node::new("prefix.100.&c[Admin\\.] ").kind(),
            NodeKind::Prefix(100, "&c[Admin.] ".into())
        );
        assert_eq!(
            *Node::new("meta.max\\.homes.5").kind(),
            NodeKind::Meta("max.homes".into(), "5".into())
        );
        assert_eq!(*Node::new("weight.10").kind(), NodeKind::Weight(10));
        assert_eq!(*Node::new("weight.x").kind(), NodeKind::Permission);
        assert_eq!(*Node::new("r=a.*b").kind(), NodeKind::Regex("a.*b".into()));
        assert_eq!(Node::meta("A.b", "c.d").key(), "meta.a\\.b.c\\.d");
        assert_eq!(
            *Node::new("displayname.The Boss").kind(),
            NodeKind::DisplayName("The Boss".into())
        );
    }

    #[test]
    fn temporary_and_negated_nodes_win() {
        let mut nodes = [
            Node::new("b"),
            Node::new("a"),
            Node::new("a").value(false),
            Node::new("a").expiry(Some(10)),
            Node::new("x.*"),
        ];
        nodes.sort_by(Node::compare);
        assert_eq!(nodes[0].expiry, Some(10));
        assert_eq!(nodes[1].key(), "x.*");
        assert!(!nodes[2].value);
        assert_eq!(nodes[4].key(), "b");
    }

    #[test]
    fn nodes_survive_json() {
        let node = Node::new("prefix.5.&aHi")
            .expiry(Some(99))
            .contexts(ContextSet::default().with("server", "x"));
        let json = node.to_json();
        assert_eq!(json["type"], "prefix");
        assert_eq!(Node::from_json(&json), Some(node));
    }

    #[test]
    fn undo_commands_match_the_node() {
        let node = Node::chat_meta(ChatMetaType::Prefix, 5, "a b")
            .expiry(Some(9))
            .contexts(ContextSet::default().with("world", "x"));
        assert_eq!(
            node.undo_command("admin", HolderType::Group, false),
            "group admin meta removetempprefix 5 \"a b\" world=x"
        );
        assert_eq!(
            Node::new("a.b").undo_command("Bob", HolderType::User, true),
            "user Bob permission unset a.b global"
        );
    }
}
