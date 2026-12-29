//! Permissions as a tree, as the website shows them.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// At most so many parts below one of the first levels, and below the others
const MAX_HIGH: usize = 500;
const MAX_LOW: usize = 100;

#[derive(Default)]
pub struct Tree {
    children: BTreeMap<String, Self>,
}

impl Tree {
    pub fn new(permissions: impl IntoIterator<Item = String>) -> Self {
        let mut root = Self::default();
        for permission in permissions {
            root.insert(&permission.to_lowercase());
        }
        root
    }

    fn insert(&mut self, permission: &str) {
        let mut node = self;
        let parts = permission.split('.').filter(|part| !part.is_empty());
        for (level, part) in parts.enumerate() {
            let limit = match level {
                0 => usize::MAX,
                1 | 2 => MAX_HIGH,
                _ => MAX_LOW,
            };
            if node.children.len() >= limit && !node.children.contains_key(part) {
                return;
            }
            node = node.children.entry(part.to_owned()).or_default();
        }
    }

    /// The part of the tree below `minecraft:command` and the like
    pub fn find(&self, scope: &str) -> Option<&Self> {
        let mut parts = scope.split('.').filter(|part| !part.is_empty());
        parts.try_fold(self, |node, part| node.children.get(&part.to_lowercase()))
    }

    /// Those without anything below them come first
    fn sorted(&self) -> Vec<(&String, &Self)> {
        let mut out: Vec<_> = self.children.iter().collect();
        out.sort_by_key(|(_, child)| !child.children.is_empty());
        out
    }

    /// Everything in the tree, one line each
    pub fn endings(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect("", &mut out);
        out
    }

    fn collect(&self, prefix: &str, out: &mut Vec<String>) {
        for (name, child) in self.sorted() {
            let full = format!("{prefix}{name}");
            let below = format!("{full}.");
            out.push(full);
            child.collect(&below, out);
        }
    }

    pub fn to_json(&self, prefix: &str) -> Value {
        let mut out = Map::new();
        for (name, child) in self.sorted() {
            let full = format!("{prefix}{name}");
            let below = child.to_json(&format!("{full}."));
            out.insert(full, below);
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn permissions_grow_a_tree() {
        let tree = ["b.x", "a.z", "a.y.One", "c", "a..z"].map(str::to_owned);
        let tree = Tree::new(tree);
        assert_eq!(
            tree.endings(),
            ["c", "a", "a.z", "a.y", "a.y.one", "b", "b.x"]
        );
        let part = tree.find("a.").unwrap();
        assert_eq!(
            part.to_json("a."),
            json!({"a.z": {}, "a.y": {"a.y.one": {}}})
        );
        assert!(tree.find("d").is_none());
        let many = (0..700).map(|n| format!("a.{n}"));
        assert_eq!(Tree::new(many).endings().len(), 501);
    }
}
