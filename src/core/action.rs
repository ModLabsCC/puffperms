//! The log: who changed what.

use serde_json::{Value, json};

use super::context::ContextSet;
use super::node::HolderType;
use super::text::Text;
use super::time;

pub const CONSOLE_ID: &str = "00000000-0000-0000-0000-000000000000";
pub const CONSOLE_NAME: &str = "Console";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetKind {
    User,
    Group,
    Track,
}

impl TargetKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::User => "USER",
            Self::Group => "GROUP",
            Self::Track => "TRACK",
        }
    }

    pub fn letter(self) -> &'static str {
        &self.name()[..1]
    }

    /// Reads `USER`, `u` and everything in between
    pub fn parse(input: &str) -> Option<Self> {
        Some(match input.chars().next()?.to_ascii_uppercase() {
            'U' => Self::User,
            'G' => Self::Group,
            'T' => Self::Track,
            _ => return None,
        })
    }
}

impl From<HolderType> for TargetKind {
    fn from(kind: HolderType) -> Self {
        match kind {
            HolderType::User => Self::User,
            HolderType::Group => Self::Group,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub kind: TargetKind,
    /// Only users have one
    pub id: Option<String>,
    pub name: String,
}

impl Target {
    pub fn user(id: &str, name: Option<&str>) -> Self {
        Self {
            kind: TargetKind::User,
            id: Some(id.to_owned()),
            name: name.unwrap_or("null").to_owned(),
        }
    }

    pub fn group(name: &str) -> Self {
        Self {
            kind: TargetKind::Group,
            id: None,
            name: name.to_owned(),
        }
    }

    pub fn track(name: &str) -> Self {
        Self {
            kind: TargetKind::Track,
            ..Self::group(name)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Action {
    /// Seconds since 1970
    pub timestamp: i64,
    pub source_id: String,
    pub source_name: String,
    pub target: Target,
    pub description: String,
}

/// A part of the description of an action
pub enum Word<'a> {
    Text(&'a str),
    Owned(String),
    Contexts(&'a ContextSet),
    Duration(Text),
}

impl<'a> From<&'a str> for Word<'a> {
    fn from(text: &'a str) -> Self {
        Self::Text(text)
    }
}

impl<'a> From<&'a String> for Word<'a> {
    fn from(text: &'a String) -> Self {
        Self::Text(text)
    }
}

impl From<String> for Word<'_> {
    fn from(text: String) -> Self {
        Self::Owned(text)
    }
}

impl From<bool> for Word<'_> {
    fn from(value: bool) -> Self {
        Self::Owned(value.to_string())
    }
}

impl From<i32> for Word<'_> {
    fn from(value: i32) -> Self {
        Self::Owned(value.to_string())
    }
}

impl<'a> From<&'a ContextSet> for Word<'a> {
    fn from(set: &'a ContextSet) -> Self {
        Self::Contexts(set)
    }
}

impl From<Text> for Word<'_> {
    fn from(text: Text) -> Self {
        Self::Duration(text)
    }
}

/// `describe(["permission".into(), "set".into(), …])`
pub fn describe<'a>(words: impl IntoIterator<Item = Word<'a>>) -> String {
    let mut out: Vec<String> = Vec::new();
    for word in words {
        match word {
            Word::Text(text) => out.push(text.to_owned()),
            Word::Owned(text) => out.push(text),
            Word::Duration(text) => out.push(text.plain("en")),
            Word::Contexts(set) => {
                for key in ["server", "world"] {
                    out.extend(set.values(key).iter().map(|value| format!("{key}={value}")));
                }
                out.extend(
                    set.iter()
                        .filter(|(key, _)| !matches!(*key, "server" | "world"))
                        .map(|(key, value)| format!("{key}={value}")),
                );
            }
        }
    }
    out.join(" ")
}

fn friendly<'a>(name: &'a str, id: Option<&'a str>) -> &'a str {
    if name.is_empty() || name == "null" {
        id.unwrap_or(name)
    } else {
        name
    }
}

impl Action {
    pub fn new(source_id: &str, source_name: &str, target: Target, description: String) -> Self {
        Self {
            timestamp: time::now(),
            source_id: source_id.to_owned(),
            source_name: source_name.to_owned(),
            target,
            description,
        }
    }

    pub fn source_name(&self) -> &str {
        friendly(&self.source_name, Some(&self.source_id))
    }

    pub fn target_name(&self) -> &str {
        friendly(&self.target.name, self.target.id.as_deref())
    }

    pub fn to_json(&self) -> Value {
        let mut target = json!({ "type": self.target.kind.name() });
        if let Some(id) = &self.target.id {
            target["uniqueId"] = json!(id);
        }
        target["name"] = json!(self.target.name);
        json!({
            "timestamp": self.timestamp,
            "source": { "uniqueId": self.source_id, "name": self.source_name },
            "target": target,
            "description": self.description,
        })
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let (source, target) = (&value["source"], &value["target"]);
        Some(Self {
            timestamp: value["timestamp"].as_i64().unwrap_or(0),
            source_id: text(&source["uniqueId"])?,
            source_name: text(&source["name"])?,
            target: Target {
                kind: TargetKind::parse(target["type"].as_str()?)?,
                id: text(&target["uniqueId"]),
                name: text(&target["name"])?,
            },
            description: text(&value["description"])?,
        })
    }
}

/// Which lines of the log somebody wants to see
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub source: Option<String>,
    pub user: Option<String>,
    pub group: Option<String>,
    pub track: Option<String>,
    pub search: Option<String>,
}

impl Filter {
    pub fn takes(&self, action: &Action) -> bool {
        let is =
            |kind: TargetKind, name: &str| action.target.kind == kind && action.target.name == name;
        // What happens to users can also be about a group or a track
        let mentions = |command: &str, name: &str| {
            action.target.kind == TargetKind::User
                && action.description.split(' ').any(|word| word == name)
                && action.description.starts_with(command)
        };
        self.source
            .as_ref()
            .is_none_or(|id| *id == action.source_id)
            && self.user.as_ref().is_none_or(|id| {
                action.target.kind == TargetKind::User && action.target.id.as_ref() == Some(id)
            })
            && self
                .group
                .as_ref()
                .is_none_or(|name| is(TargetKind::Group, name) || mentions("parent", name))
            && self.track.as_ref().is_none_or(|name| {
                is(TargetKind::Track, name) || mentions("promote", name) || mentions("demote", name)
            })
            && self.search.as_ref().is_none_or(|search| {
                let search = search.to_lowercase();
                [
                    &action.source_name,
                    &action.target.name,
                    &action.description,
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&search))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action() -> Action {
        let contexts = ContextSet::from_iter([("a", "b"), ("server", "x")]);
        let target = Target::user("c1d60c50-70b5-4722-8057-87767557e50d", Some("Bob"));
        let what = describe([
            "parent".into(),
            "add".into(),
            "admin".into(),
            (&contexts).into(),
        ]);
        Action::new(CONSOLE_ID, CONSOLE_NAME, target, what)
    }

    #[test]
    fn actions_survive_json() {
        assert_eq!(Action::from_json(&action().to_json()), Some(action()));
        assert_eq!(action().description, "parent add admin server=x a=b");
        assert_eq!(Action::from_json(&json!({})), None);
    }

    #[test]
    fn the_log_can_be_searched() {
        let filter = |change: fn(&mut Filter)| {
            let mut filter = Filter::default();
            change(&mut filter);
            filter.takes(&action())
        };
        assert!(filter(|f| f.search = Some("BOB".into())));
        assert!(!filter(|f| f.search = Some("alice".into())));
        assert!(filter(|f| f.group = Some("admin".into())));
        assert!(!filter(|f| f.track = Some("admin".into())));
        assert!(filter(|f| f.source = Some(CONSOLE_ID.into())));
    }
}
