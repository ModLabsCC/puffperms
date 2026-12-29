//! Where a permission counts, such as `server=lobby` or `world=overworld`.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Map, Value};

/// A sorted set of `key=value` pairs. A key can have several values
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ContextSet(Arc<BTreeSet<(String, String)>>);

/// Whether one or all values of a key have to match
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SatisfyMode {
    #[default]
    AtLeastOneValuePerKey,
    AllValuesPerKey,
}

impl ContextSet {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// Adds a pair. Keys and values are lower case. Empty ones are left out, and `server=global` and
    /// `world=global`, which mean everywhere
    pub fn add(&mut self, key: &str, value: &str) {
        let (key, value) = (key.trim().to_lowercase(), value.trim().to_lowercase());
        let everywhere = value == "global" && matches!(key.as_str(), "server" | "world");
        if !key.is_empty() && !value.is_empty() && !everywhere {
            Arc::make_mut(&mut self.0).insert((key, value));
        }
    }

    #[cfg(test)]
    pub fn with(mut self, key: &str, value: &str) -> Self {
        self.add(key, value);
        self
    }

    pub fn merge(&mut self, other: &Self) {
        for (key, value) in other.iter() {
            self.add(key, value);
        }
    }

    pub fn remove_key(&mut self, key: &str) {
        if self.contains_key(key) {
            Arc::make_mut(&mut self.0).retain(|(k, _)| k != key);
        }
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.iter().any(|(k, _)| k == key)
    }

    pub fn contains(&self, key: &str, value: &str) -> bool {
        self.iter().any(|(k, v)| k == key && v == value)
    }

    pub fn values(&self, key: &str) -> Vec<&str> {
        self.iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, value)| value)
            .collect()
    }

    /// Whether something with this context counts for a player with the context `other`
    pub fn is_satisfied_by(&self, other: &Self, mode: SatisfyMode) -> bool {
        if self.is_empty() {
            return true;
        }
        if other.is_empty() {
            return false;
        }
        match mode {
            SatisfyMode::AllValuesPerKey => self.iter().all(|(k, v)| other.contains(k, v)),
            SatisfyMode::AtLeastOneValuePerKey => self
                .iter()
                .all(|(key, _)| self.values(key).iter().any(|v| other.contains(key, v))),
        }
    }

    /// Sorts more exact contexts to the end
    pub fn compare(&self, other: &Self) -> Ordering {
        (!self.is_empty())
            .cmp(&!other.is_empty())
            .then_with(|| {
                self.contains_key("server")
                    .cmp(&other.contains_key("server"))
            })
            .then_with(|| self.contains_key("world").cmp(&other.contains_key("world")))
            .then_with(|| self.len().cmp(&other.len()))
            .then_with(|| self.0.cmp(&other.0))
    }

    /// `{"server":"lobby","world":["a","b"]}`
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        for (key, value) in self.iter() {
            let value = Value::String(value.to_owned());
            match out.get_mut(key) {
                None => {
                    out.insert(key.to_owned(), value);
                }
                Some(Value::Array(values)) => values.push(value),
                Some(single) => *single = Value::Array(vec![single.take(), value]),
            }
        }
        Value::Object(out)
    }

    pub fn from_json(value: &Value) -> Self {
        let mut out = Self::default();
        for (key, value) in value.as_object().into_iter().flatten() {
            match value {
                Value::Array(values) => {
                    for value in values {
                        out.add(key, &scalar(value));
                    }
                }
                value => out.add(key, &scalar(value)),
            }
        }
        out
    }

    /// Reads the text of a database column
    pub fn from_json_str(input: &str) -> Self {
        serde_json::from_str(input).map_or_else(|_| Self::default(), |json| Self::from_json(&json))
    }
}

/// A plain value as text, whatever type a file format gave it
pub fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

impl<K: AsRef<str>, V: AsRef<str>> FromIterator<(K, V)> for ContextSet {
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self {
        let mut out = Self::default();
        for (key, value) in iter {
            out.add(key.as_ref(), value.as_ref());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contexts_are_satisfied_by_one_or_all_values() {
        let node = ContextSet::from_iter([("server", "a"), ("server", "b")]);
        let player = ContextSet::from_iter([("server", "A"), ("world", "nether")]);
        assert!(node.is_satisfied_by(&player, SatisfyMode::AtLeastOneValuePerKey));
        assert!(!node.is_satisfied_by(&player, SatisfyMode::AllValuesPerKey));
        assert!(ContextSet::default().is_satisfied_by(&player, SatisfyMode::AllValuesPerKey));
        assert!(!node.is_satisfied_by(&ContextSet::default(), SatisfyMode::default()));
    }

    #[test]
    fn contexts_survive_json() {
        let set = ContextSet::from_iter([("server", "a"), ("server", "b"), ("world", "x")]);
        assert_eq!(
            set.to_json().to_string(),
            r#"{"server":["a","b"],"world":"x"}"#
        );
        assert_eq!(ContextSet::from_json(&set.to_json()), set);
    }

    #[test]
    fn exact_contexts_sort_last() {
        let global = ContextSet::default();
        let world = ContextSet::default().with("world", "a");
        let server = ContextSet::default().with("server", "a");
        assert_eq!(global.compare(&world), Ordering::Less);
        assert_eq!(world.compare(&server), Ordering::Less);
    }
}
