//! Users, groups and tracks as YAML, JSON and TOML, in the format of LuckPerms.

use serde_json::{Map, Value, json};

use crate::core::context::{ContextSet, scalar};
use crate::core::holder::{Group, NodeMap, Track, User};
use crate::core::node::{ChatMetaType, Node, NodeKind};

/// YAML writes `- some.permission`, the others a small table for each node
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Yaml,
    Plain,
}

fn attributes(node: &Node, first: Option<(&str, Value)>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some((key, value)) = first {
        out.insert(key.to_owned(), value);
    }
    if let Some(expiry) = node.expiry {
        out.insert("expiry".into(), json!(expiry));
    }
    if !node.contexts.is_empty() {
        out.insert("context".into(), node.contexts.to_json());
    }
    out
}

pub fn write_nodes(out: &mut Map<String, Value>, nodes: &NodeMap, style: Style) {
    let mut sections: [(&str, Vec<Value>); 5] =
        ["permissions", "parents", "prefixes", "suffixes", "meta"].map(|name| (name, Vec::new()));
    for node in nodes.iter() {
        let plain =
            style == Style::Yaml && node.value && !node.is_temporary() && node.contexts.is_empty();
        let (section, field, key, attributes) = match node.kind() {
            NodeKind::Prefix(priority, value) if node.value => (
                2,
                "prefix",
                value.as_str(),
                attributes(node, Some(("priority", json!(priority)))),
            ),
            NodeKind::Suffix(priority, value) if node.value => (
                3,
                "suffix",
                value.as_str(),
                attributes(node, Some(("priority", json!(priority)))),
            ),
            NodeKind::Meta(key, value) if node.value => (
                4,
                "key",
                key.as_str(),
                attributes(node, Some(("value", json!(value)))),
            ),
            NodeKind::Inheritance(group) if node.value => {
                if plain {
                    sections[1].1.push(json!(group));
                    continue;
                }
                (1, "group", group.as_str(), attributes(node, None))
            }
            _ => {
                if plain {
                    sections[0].1.push(json!(node.key()));
                    continue;
                }
                (
                    0,
                    "permission",
                    node.key(),
                    attributes(node, Some(("value", json!(node.value)))),
                )
            }
        };
        let entry = if style == Style::Yaml && !key.is_empty() {
            json!({ key: attributes })
        } else {
            let mut entry = Map::new();
            entry.insert(field.to_owned(), json!(key));
            entry.extend(attributes);
            Value::Object(entry)
        };
        sections[section].1.push(entry);
    }
    for (name, entries) in sections {
        if !entries.is_empty() {
            out.insert(name.to_owned(), Value::Array(entries));
        }
    }
}

/// The key of a node and what else is known about it
fn entry<'a>(value: &'a Value, field: &str) -> Option<(String, &'a Value)> {
    let map = value.as_object()?;
    if map.len() == 1
        && let Some((key, attributes)) = map.iter().next()
        && key != field
        && !key.is_empty()
    {
        return Some((key.clone(), attributes));
    }
    map.get(field).map(|key| (scalar(key), value))
}

fn with_attributes(node: Node, attributes: &Value) -> Node {
    let mut contexts = attributes
        .get("context")
        .map(ContextSet::from_json)
        .unwrap_or_default();
    for key in ["server", "world"] {
        if let Some(value) = attributes.get(key) {
            contexts.add(key, &scalar(value));
        }
    }
    let expiry = attributes.get("expiry").and_then(Value::as_i64);
    node.expiry(expiry).contexts(contexts)
}

pub fn read_nodes(document: &Value) -> NodeMap {
    let section = |name: &str| {
        document
            .get(name)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let mut nodes = Vec::new();
    for value in section("permissions") {
        if let Some((key, attributes)) = entry(value, "permission") {
            if !key.is_empty() {
                let on = attributes
                    .get("value")
                    .is_none_or(|on| scalar(on) == "true");
                nodes.push(with_attributes(Node::new(&key).value(on), attributes));
            }
        } else if !scalar(value).is_empty() {
            nodes.push(Node::new(&scalar(value)));
        }
    }
    for value in section("parents") {
        if let Some((group, attributes)) = entry(value, "group") {
            nodes.push(with_attributes(Node::parent(&group), attributes));
        } else if !scalar(value).is_empty() {
            nodes.push(Node::parent(&scalar(value)));
        }
    }
    for (name, field, kind) in [
        ("prefixes", "prefix", ChatMetaType::Prefix),
        ("suffixes", "suffix", ChatMetaType::Suffix),
    ] {
        for (value, attributes) in section(name).iter().filter_map(|value| entry(value, field)) {
            let priority = attributes
                .get("priority")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let priority = i32::try_from(priority).unwrap_or(0);
            nodes.push(with_attributes(
                Node::chat_meta(kind, priority, &value),
                attributes,
            ));
        }
    }
    for (key, attributes) in section("meta")
        .iter()
        .filter_map(|value| entry(value, "key"))
    {
        if !key.is_empty() {
            let value = attributes
                .get("value")
                .map_or_else(|| "null".into(), scalar);
            nodes.push(with_attributes(Node::meta(&key, &value), attributes));
        }
    }
    nodes.into_iter().collect()
}

pub fn write_user(user: &User, style: Style, with_id: bool) -> Value {
    let mut out = Map::new();
    if with_id {
        out.insert("uuid".into(), json!(user.id));
    }
    out.insert(
        "name".into(),
        json!(user.username.as_deref().unwrap_or("null")),
    );
    let key = if style == Style::Yaml {
        "primary-group"
    } else {
        "primaryGroup"
    };
    out.insert(key.into(), json!(user.stored_primary_group()));
    write_nodes(&mut out, &user.nodes, style);
    Value::Object(out)
}

pub fn read_user(id: &str, document: &Value) -> User {
    let text = |key: &str| {
        document
            .get(key)
            .map(scalar)
            .filter(|text| !text.is_empty())
    };
    let mut user = User::new(id);
    user.username = text("name").filter(|name| name != "null");
    user.primary_group = text("primary-group")
        .or_else(|| text("primaryGroup"))
        .map(|group| group.to_lowercase());
    user.nodes = read_nodes(document);
    user.give_default_if_needed();
    user
}

pub fn write_group(group: &Group, style: Style, with_name: bool) -> Value {
    let mut out = Map::new();
    if with_name {
        out.insert("name".into(), json!(group.name));
    }
    write_nodes(&mut out, &group.nodes, style);
    Value::Object(out)
}

pub fn read_group(name: &str, document: &Value) -> Group {
    let mut group = Group::new(name);
    group.nodes = read_nodes(document);
    group
}

pub fn write_track(track: &Track, with_name: bool) -> Value {
    if with_name {
        json!({ "name": track.name, "groups": track.groups })
    } else {
        json!({ "groups": track.groups })
    }
}

pub fn read_track(name: &str, document: &Value) -> Track {
    let groups = document.get("groups").and_then(Value::as_array);
    Track {
        name: name.to_lowercase(),
        groups: groups.into_iter().flatten().map(scalar).collect(),
    }
}
