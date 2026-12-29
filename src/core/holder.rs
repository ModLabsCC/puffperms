//! Users, groups and tracks, and the nodes they have.

use std::collections::BTreeSet;

use super::context::ContextSet;
use super::node::{Equality, HolderType, Node, NodeKind, Origin};

pub const DEFAULT_GROUP: &str = "default";

/// Nodes in the order in which they win
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeMap(Vec<Node>);

impl NodeMap {
    pub fn iter(&self) -> std::slice::Iter<'_, Node> {
        self.0.iter()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn to_vec(&self) -> Vec<Node> {
        self.0.clone()
    }

    /// Adds a node and takes away what it replaces
    pub fn add(&mut self, node: Node) {
        self.0
            .retain(|other| !node.matches(other, Equality::IgnoreExpiryTimeAndValue));
        let at = self
            .0
            .partition_point(|other| other.compare_with_context(&node).is_lt());
        self.0.insert(at, node);
    }

    /// Takes away nodes with the same key and context, whatever value they have
    pub fn remove(&mut self, node: &Node) {
        self.0
            .retain(|other| !node.matches(other, Equality::IgnoreExpiryTimeAndValue));
    }

    pub fn remove_exact(&mut self, node: &Node) {
        self.0.retain(|other| other != node);
    }

    /// Whether something was taken away
    pub fn remove_if(&mut self, mut predicate: impl FnMut(&Node) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|node| !predicate(node));
        self.0.len() != before
    }

    pub fn replace(&mut self, nodes: impl IntoIterator<Item = Node>) {
        self.0 = nodes.into_iter().collect();
        self.0.sort_by(Node::compare_with_context);
        self.0.dedup();
    }

    /// What has to go and what has to come to get from here to `after`
    pub fn changes_to(&self, after: &Self) -> (Vec<Node>, Vec<Node>) {
        let missing = |from: &Self, other: &Self| {
            let other: std::collections::HashSet<&Node> = other.iter().collect();
            from.iter()
                .filter(|node| !other.contains(node))
                .cloned()
                .collect()
        };
        (missing(self, after), missing(after, self))
    }

    /// Makes the changes from [`changes_to`](Self::changes_to) here, and keeps everything that
    /// somebody else changed meanwhile
    pub fn apply(&mut self, removed: &[Node], added: &[Node]) {
        for node in removed {
            self.remove_exact(node);
        }
        for node in added {
            self.add(node.clone());
        }
    }

    /// The groups in exactly this context
    pub fn parents_in(&self, contexts: &ContextSet) -> Vec<&Node> {
        self.0
            .iter()
            .filter(|node| node.value && node.contexts == *contexts && node.group_name().is_some())
            .collect()
    }
}

impl FromIterator<Node> for NodeMap {
    fn from_iter<T: IntoIterator<Item = Node>>(iter: T) -> Self {
        let mut out = Self::default();
        out.replace(iter);
        out
    }
}

/// What happened to a change
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutation {
    Success,
    AlreadyHas,
    Lacks,
}

impl Mutation {
    pub fn is_success(self) -> bool {
        self == Self::Success
    }
}

/// What to do if a holder already has a temporary node
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TemporaryMerge {
    #[default]
    None,
    AddToExisting,
    ReplaceIfLonger,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HolderId {
    User(String),
    Group(String),
}

impl HolderId {
    pub fn kind(&self) -> HolderType {
        match self {
            Self::User(_) => HolderType::User,
            Self::Group(_) => HolderType::Group,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::User(name) | Self::Group(name) => name,
        }
    }

    pub fn origin(&self) -> Origin {
        Origin {
            kind: self.kind(),
            name: self.name().to_owned(),
        }
    }
}

/// A player. `id` is the UUID with dashes
#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: String,
    pub username: Option<String>,
    /// The stored primary group. None means `default`
    pub primary_group: Option<String>,
    pub nodes: NodeMap,
    /// Nodes that are gone after a restart
    pub transient: NodeMap,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Group {
    pub name: String,
    pub nodes: NodeMap,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Track {
    pub name: String,
    pub groups: Vec<String>,
}

/// Something that has nodes
pub trait Holder: Clone {
    fn id(&self) -> HolderId;
    fn nodes(&self) -> &NodeMap;
    fn nodes_mut(&mut self) -> &mut NodeMap;

    fn has(&self, node: &Node, equality: Equality) -> bool {
        self.nodes()
            .iter()
            .any(|other| node.matches(other, equality))
    }

    fn set_node(&mut self, node: Node) -> Mutation {
        if self.has(&node, Equality::IgnoreExpiryTime) || self.is_itself(&node) {
            return Mutation::AlreadyHas;
        }
        self.nodes_mut().add(node);
        Mutation::Success
    }

    /// Whether the node would make a group its own parent
    fn is_itself(&self, node: &Node) -> bool {
        matches!(self.id(), HolderId::Group(name) if node.group_name() == Some(&name))
    }

    /// Sets a temporary node. Returns the node as it is now
    fn set_temporary(&mut self, node: Node, merge: TemporaryMerge, now: i64) -> (Mutation, Node) {
        if let Some(expiry) = node.expiry
            && merge != TemporaryMerge::None
            && let Some(old) = self
                .nodes()
                .iter()
                .find(|other| node.matches(other, Equality::IgnoreExpiryTimeAndValue))
                .cloned()
        {
            let old_expiry = old.expiry.unwrap_or_default();
            let merged = match merge {
                TemporaryMerge::AddToExisting => {
                    Some(node.clone().expiry(Some(old_expiry + (expiry - now))))
                }
                TemporaryMerge::ReplaceIfLonger if expiry > old_expiry => Some(node.clone()),
                _ => None,
            };
            if let Some(merged) = merged {
                self.nodes_mut().add(merged.clone());
                return (Mutation::Success, merged);
            }
        }
        (self.set_node(node.clone()), node)
    }

    fn unset_node(&mut self, node: &Node) -> Mutation {
        if !self.has(node, Equality::IgnoreExpiryTimeAndValue) {
            return Mutation::Lacks;
        }
        self.nodes_mut().remove(node);
        Mutation::Success
    }

    /// Takes `seconds` away from a temporary node. Returns what is left of it
    fn shorten_node(&mut self, node: &Node, seconds: i64, now: i64) -> (Mutation, Option<Node>) {
        let old = self
            .nodes()
            .iter()
            .find(|other| node.matches(other, Equality::IgnoreExpiryTimeAndValue))
            .cloned();
        if let Some(old) = old
            && let Some(expiry) = old.expiry
            && expiry - seconds > now
        {
            let shorter = old.expiry(Some(expiry - seconds));
            self.nodes_mut().add(shorter.clone());
            return (Mutation::Success, Some(shorter));
        }
        (self.unset_node(node), None)
    }

    /// Takes away what is over. Returns whether there was something
    fn remove_expired(&mut self, now: i64) -> bool {
        self.nodes_mut().remove_if(|node| node.has_expired(now))
    }
}

impl Holder for User {
    fn id(&self) -> HolderId {
        HolderId::User(self.id.clone())
    }

    fn nodes(&self) -> &NodeMap {
        &self.nodes
    }

    fn nodes_mut(&mut self) -> &mut NodeMap {
        &mut self.nodes
    }
}

impl Holder for Group {
    fn id(&self) -> HolderId {
        HolderId::Group(self.name.clone())
    }

    fn nodes(&self) -> &NodeMap {
        &self.nodes
    }

    fn nodes_mut(&mut self) -> &mut NodeMap {
        &mut self.nodes
    }
}

impl User {
    /// Somebody new, who is in the group `default`
    pub fn new(id: &str) -> Self {
        let mut user = Self {
            id: id.to_lowercase(),
            username: None,
            primary_group: None,
            nodes: NodeMap::default(),
            transient: NodeMap::default(),
        };
        user.give_default_if_needed();
        user
    }

    pub fn display_name(&self) -> &str {
        self.username.as_deref().unwrap_or(&self.id)
    }

    pub fn stored_primary_group(&self) -> &str {
        self.primary_group.as_deref().unwrap_or(DEFAULT_GROUP)
    }

    pub fn set_primary_group(&mut self, group: &str) {
        self.primary_group = (!group.is_empty()).then(|| group.to_lowercase());
    }

    /// Everybody is in at least one group. Returns whether something changed
    pub fn give_default_if_needed(&mut self) -> bool {
        let global: Vec<String> = self
            .nodes
            .parents_in(&ContextSet::default())
            .iter()
            .filter_map(|node| node.group_name().map(str::to_owned))
            .collect();
        let mut changed = false;
        if let Some(first) = global.first()
            && !global
                .iter()
                .any(|group| group == self.stored_primary_group())
        {
            self.set_primary_group(first);
            changed = true;
        }
        if self.primary_group.is_none() && !global.is_empty() {
            self.primary_group = Some(DEFAULT_GROUP.to_owned());
        }
        if global.is_empty() {
            self.set_primary_group(DEFAULT_GROUP);
            self.nodes.add(Node::parent(DEFAULT_GROUP));
            changed = true;
        }
        changed
    }

    /// Whether there is something about this user that is worth saving
    pub fn is_default(&self) -> bool {
        self.stored_primary_group() == DEFAULT_GROUP
            && self.nodes.len() == 1
            && self.nodes.iter().all(|node| {
                node.value
                    && !node.is_temporary()
                    && node.contexts.is_empty()
                    && node.group_name() == Some(DEFAULT_GROUP)
            })
    }
}

impl Group {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_lowercase(),
            nodes: NodeMap::default(),
        }
    }

    /// The highest weight that is set on the group itself
    pub fn own_weight(&self) -> Option<i32> {
        self.nodes
            .iter()
            .filter(|node| node.value)
            .filter_map(|node| match node.kind() {
                NodeKind::Weight(weight) => Some(*weight),
                _ => None,
            })
            .max()
    }

    /// Weights that are set in any context, for lists
    pub fn own_display_name(&self) -> Option<&str> {
        self.nodes
            .iter()
            .filter(|node| node.value && node.contexts.is_empty())
            .find_map(|node| match node.kind() {
                NodeKind::DisplayName(name) => Some(name.as_str()),
                _ => None,
            })
    }
}

/// How a promotion or demotion went
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackMove {
    Moved {
        from: String,
        to: String,
    },
    /// Onto the first group of the track, or not because of a flag
    AddedToFirst(Option<String>),
    /// Off the first group of the track, or not because of a flag
    RemovedFromFirst(Option<String>),
    EndOfTrack,
    NotOnTrack,
    Ambiguous,
    /// A group of the track is gone
    Malformed(String),
    NotAllowed,
}

impl Track {
    pub fn contains(&self, group: &str) -> bool {
        self.groups.iter().any(|other| other == group)
    }

    fn position(&self, group: &str) -> Option<usize> {
        self.groups.iter().position(|other| other == group)
    }

    /// The node of the user that is on this track, if there is exactly one
    fn current(&self, user: &User, contexts: &ContextSet) -> Result<Option<Node>, TrackMove> {
        let mut nodes = user.nodes.parents_in(contexts);
        nodes.retain(|node| node.group_name().is_some_and(|group| self.contains(group)));
        match nodes[..] {
            [] => Ok(None),
            [node] => Ok(Some(node.clone())),
            _ => Err(TrackMove::Ambiguous),
        }
    }

    fn swap(user: &mut User, old: &Node, from: &str, to: &str) {
        user.nodes.remove(old);
        user.nodes.add(
            Node::parent(to)
                .expiry(old.expiry)
                .contexts(old.contexts.clone()),
        );
        if old.contexts.is_empty() && user.stored_primary_group() == from {
            user.set_primary_group(to);
        }
    }

    pub fn promote(
        &self,
        user: &mut User,
        contexts: &ContextSet,
        exists: &dyn Fn(&str) -> bool,
        allowed: &dyn Fn(&str) -> bool,
        add_to_first: bool,
    ) -> TrackMove {
        let old = match self.current(user, contexts) {
            Ok(old) => old,
            Err(error) => return error,
        };
        let Some(old) = old else {
            let Some(first) = self.groups.first().filter(|_| add_to_first) else {
                return TrackMove::AddedToFirst(None);
            };
            if !exists(first) {
                return TrackMove::Malformed(first.clone());
            }
            if !allowed(first) {
                return TrackMove::NotAllowed;
            }
            user.set_node(Node::parent(first).contexts(contexts.clone()));
            return TrackMove::AddedToFirst(Some(first.clone()));
        };
        let from = old.group_name().unwrap_or_default().to_owned();
        let next = self
            .position(&from)
            .and_then(|position| self.groups.get(position + 1));
        let Some(next) = next else {
            return TrackMove::EndOfTrack;
        };
        if !exists(next) {
            return TrackMove::Malformed(next.clone());
        }
        if !allowed(next) {
            return TrackMove::NotAllowed;
        }
        Self::swap(user, &old, &from, next);
        TrackMove::Moved {
            from,
            to: next.clone(),
        }
    }

    pub fn demote(
        &self,
        user: &mut User,
        contexts: &ContextSet,
        exists: &dyn Fn(&str) -> bool,
        allowed: &dyn Fn(&str) -> bool,
        remove_from_first: bool,
    ) -> TrackMove {
        let old = match self.current(user, contexts) {
            Ok(Some(old)) => old,
            Ok(None) => return TrackMove::NotOnTrack,
            Err(error) => return error,
        };
        let from = old.group_name().unwrap_or_default().to_owned();
        if !allowed(&from) {
            return TrackMove::NotAllowed;
        }
        let previous = self
            .position(&from)
            .and_then(|position| position.checked_sub(1))
            .and_then(|position| self.groups.get(position));
        let Some(previous) = previous else {
            if !remove_from_first {
                return TrackMove::RemovedFromFirst(None);
            }
            user.nodes.remove(&old);
            user.give_default_if_needed();
            return TrackMove::RemovedFromFirst(Some(from));
        };
        if !exists(previous) {
            return TrackMove::Malformed(previous.clone());
        }
        Self::swap(user, &old, &from, previous);
        TrackMove::Moved {
            from,
            to: previous.clone(),
        }
    }
}

/// Every group name that the tracks and nodes speak of
pub fn mentioned_groups<'a>(nodes: impl Iterator<Item = &'a Node>) -> BTreeSet<String> {
    nodes
        .filter_map(|node| node.group_name().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000;

    fn user() -> User {
        User::new("c1d60c50-70b5-4722-8057-87767557e50d")
    }

    #[test]
    fn everybody_is_in_a_group() {
        let mut user = user();
        assert!(user.is_default());
        user.unset_node(&Node::parent("default"));
        user.set_node(Node::parent("admin"));
        assert!(user.give_default_if_needed());
        assert_eq!(user.stored_primary_group(), "admin");
        user.unset_node(&Node::parent("admin"));
        assert!(user.give_default_if_needed());
        assert!(user.is_default());
    }

    #[test]
    fn a_new_value_replaces_the_old_one() {
        let mut group = Group::new("Admin");
        assert_eq!(group.name, "admin");
        assert!(group.set_node(Node::new("a.b")).is_success());
        assert_eq!(group.set_node(Node::new("a.b")), Mutation::AlreadyHas);
        assert!(group.set_node(Node::new("a.b").value(false)).is_success());
        assert_eq!(group.nodes.len(), 1);
        assert_eq!(group.set_node(Node::parent("admin")), Mutation::AlreadyHas);
    }

    #[test]
    fn temporary_nodes_merge() {
        let node = |expiry| Node::new("a").expiry(Some(expiry));
        let mut user = user();
        let add = TemporaryMerge::AddToExisting;
        user.set_temporary(node(NOW + 100), add, NOW);
        let (result, merged) = user.set_temporary(node(NOW + 50), add, NOW);
        assert_eq!(
            (result, merged.expiry),
            (Mutation::Success, Some(NOW + 150))
        );
        let longer = TemporaryMerge::ReplaceIfLonger;
        assert_eq!(
            user.set_temporary(node(NOW + 10), longer, NOW).0,
            Mutation::AlreadyHas
        );
        assert_eq!(
            user.set_temporary(node(NOW + 999), longer, NOW).0,
            Mutation::Success
        );
        assert_eq!(
            user.set_temporary(node(NOW + 9999), TemporaryMerge::None, NOW)
                .0,
            Mutation::AlreadyHas
        );
        let (_, left) = user.shorten_node(&node(1), 900, NOW);
        assert_eq!(left.and_then(|node| node.expiry), Some(NOW + 99));
        assert_eq!(
            user.shorten_node(&node(1), 900, NOW),
            (Mutation::Success, None)
        );
        assert!(user.is_default());
    }

    #[test]
    fn tracks_move_users() {
        let track = Track {
            name: "staff".into(),
            groups: ["default", "mod", "admin"].map(str::to_owned).into(),
        };
        let everywhere = ContextSet::default();
        let yes = |_: &str| true;
        let mut user = user();
        let up = |user: &mut User| track.promote(user, &everywhere, &yes, &yes, true);
        assert!(matches!(up(&mut user), TrackMove::Moved { to, .. } if to == "mod"));
        assert_eq!(user.stored_primary_group(), "mod");
        up(&mut user);
        assert_eq!(up(&mut user), TrackMove::EndOfTrack);
        for _ in 0..2 {
            track.demote(&mut user, &everywhere, &yes, &yes, true);
        }
        assert!(user.is_default());
        let down = track.demote(&mut user, &everywhere, &yes, &yes, false);
        assert_eq!(down, TrackMove::RemovedFromFirst(None));
        let no = |_: &str| false;
        let lobby = ContextSet::default().with("server", "lobby");
        assert_eq!(
            track.promote(&mut user, &lobby, &no, &yes, true),
            TrackMove::Malformed("default".into())
        );
    }
}
