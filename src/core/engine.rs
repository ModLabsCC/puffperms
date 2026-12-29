//! Works out what a player or a group may do: inheritance, wildcards, prefixes and meta.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use fancy_regex::Regex;

use super::config::{
    Config, Duplicates, MetaSelection, MetaStack, PrimaryGroupCalculation, Traversal,
};
use super::context::ContextSet;
use super::holder::{DEFAULT_GROUP, Group, HolderId, NodeMap, Track, User};
use super::node::{ChatMetaType, HolderType, Node, NodeKind};
use super::shorthand;

/// What is asked for: which contexts count, and whether groups are looked at
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Query {
    /// None takes every node, whatever its context
    pub contexts: Option<ContextSet>,
    pub inherit: bool,
}

impl Query {
    pub fn contextual(contexts: ContextSet) -> Self {
        Self {
            contexts: Some(contexts),
            inherit: true,
        }
    }

    /// Everything, whatever its context
    pub const EVERYTHING: Self = Self {
        contexts: None,
        inherit: true,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Tristate {
    True,
    False,
    #[default]
    Undefined,
}

impl Tristate {
    pub fn from_bool(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }

    pub fn as_bool(self) -> bool {
        self == Self::True
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::True => "true",
            Self::False => "false",
            Self::Undefined => "undefined",
        }
    }
}

/// The answer to a permission check, and why
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckResult {
    pub result: Tristate,
    pub processor: Option<&'static str>,
    pub node: Option<Node>,
}

/// Prefix, suffix and meta values
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetaData {
    pub meta: BTreeMap<String, Vec<String>>,
    /// The one value that counts for each key
    pub selected: BTreeMap<String, String>,
    pub prefixes: BTreeMap<i32, String>,
    pub suffixes: BTreeMap<i32, String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub primary_group: Option<String>,
    pub weight: Option<i32>,
}

/// Everything that was worked out for a holder and a query
#[derive(Debug)]
pub struct CachedData {
    /// Lower case permission and the node that decides about it
    pub permissions: HashMap<String, Node>,
    regexes: Vec<(Regex, Node)>,
    pub meta: MetaData,
    wildcards: bool,
    sponge_wildcards: bool,
    lookups: RefCell<HashMap<String, CheckResult>>,
}

/// Groups, tracks and settings, which every calculation needs
#[derive(Clone, Copy)]
pub struct World<'a> {
    pub config: &'a Config,
    pub groups: &'a BTreeMap<String, Group>,
    pub tracks: &'a BTreeMap<String, Track>,
}

/// A user or a group while the tree of groups is walked
#[derive(Clone, Copy)]
pub enum Subject<'a> {
    User(&'a User),
    Group(&'a Group),
}

impl<'a> Subject<'a> {
    pub fn id(self) -> HolderId {
        match self {
            Self::User(user) => HolderId::User(user.id.clone()),
            Self::Group(group) => HolderId::Group(group.name.clone()),
        }
    }

    fn maps(self) -> impl Iterator<Item = &'a NodeMap> {
        let (transient, normal) = match self {
            Self::User(user) => (Some(&user.transient), &user.nodes),
            Self::Group(group) => (None, &group.nodes),
        };
        transient.into_iter().chain([normal])
    }

    fn nodes(self) -> impl Iterator<Item = &'a Node> {
        self.maps().flat_map(NodeMap::iter)
    }
}

impl<'a> World<'a> {
    fn satisfies(self, node: &Node, query: &Query) -> bool {
        let Some(contexts) = &query.contexts else {
            return true;
        };
        let parent = node.group_name().is_some();
        let c = self.config;
        let (server, world) = if parent {
            (c.apply_global_groups, c.apply_global_world_groups)
        } else {
            (c.include_global, c.include_global_world)
        };
        (server || node.contexts.contains_key("server"))
            && (world || node.contexts.contains_key("world"))
            && node.contexts.is_satisfied_by(contexts, c.satisfy_mode)
    }

    pub fn weight(self, group: &Group) -> Option<i32> {
        group
            .own_weight()
            .or_else(|| self.config.group_weights.get(&group.name).copied())
    }

    pub fn display_name(self, group: &Group) -> Option<String> {
        group
            .own_display_name()
            .map(str::to_owned)
            .or_else(|| self.config.group_name_rewrites.get(&group.name).cloned())
            .filter(|name| *name != group.name)
    }

    /// Finds a group by its name or by its display name
    pub fn find_group(self, name: &str) -> Option<&'a Group> {
        self.groups.get(&name.to_lowercase()).or_else(|| {
            self.groups.values().find(|group| {
                self.display_name(group)
                    .is_some_and(|other| other.eq_ignore_ascii_case(name))
            })
        })
    }

    /// The groups right above, the most important ones first
    fn parents(self, subject: Subject<'a>, origin: Subject<'a>, query: &Query) -> Vec<Subject<'a>> {
        let mut groups: Vec<&Group> = Vec::new();
        for node in subject.nodes() {
            if node.value
                && let Some(group) = node.group_name().and_then(|name| self.groups.get(name))
                && self.satisfies(node, query)
                && !groups.iter().any(|other| other.name == group.name)
            {
                groups.push(group);
            }
        }
        groups.sort_by_key(|group| std::cmp::Reverse(self.rank(group, origin)));
        groups.into_iter().map(Subject::Group).collect()
    }

    fn rank(self, group: &Group, origin: Subject<'_>) -> (i32, bool) {
        let primary = match origin {
            Subject::User(user) => user.stored_primary_group() == group.name,
            Subject::Group(_) => false,
        };
        (self.weight(group).unwrap_or(0), primary)
    }

    /// The holder itself and every group it inherits from, the most important ones first
    pub fn tree(self, start: Subject<'a>, query: &Query) -> Vec<Subject<'a>> {
        let mut out = Vec::new();
        if !query.inherit {
            return vec![start];
        }
        let mut seen = HashSet::from([start.id()]);
        match self.config.inheritance_traversal {
            Traversal::BreadthFirst => {
                let mut queue = VecDeque::from([start]);
                while let Some(subject) = queue.pop_front() {
                    out.push(subject);
                    for parent in self.parents(subject, start, query) {
                        if seen.insert(parent.id()) {
                            queue.push_back(parent);
                        }
                    }
                }
            }
            order => self.depth_first(start, start, query, order, &mut seen, &mut out),
        }
        if self.config.post_traversal_sort {
            out.sort_by_key(|subject| match subject {
                Subject::User(_) => (false, std::cmp::Reverse((0, false))),
                Subject::Group(group) => (true, std::cmp::Reverse(self.rank(group, start))),
            });
        }
        out
    }

    fn depth_first(
        self,
        subject: Subject<'a>,
        origin: Subject<'a>,
        query: &Query,
        order: Traversal,
        seen: &mut HashSet<HolderId>,
        out: &mut Vec<Subject<'a>>,
    ) {
        if order == Traversal::DepthFirstPreOrder {
            out.push(subject);
        }
        for parent in self.parents(subject, origin, query) {
            if seen.insert(parent.id()) {
                self.depth_first(parent, origin, query, order, seen, out);
            }
        }
        if order == Traversal::DepthFirstPostOrder {
            out.push(subject);
        }
    }

    /// Every node that counts, with the holder it comes from. The first one of a key wins
    pub fn resolve(self, start: Subject<'a>, query: &Query) -> Vec<Node> {
        let mut out = Vec::new();
        for subject in self.tree(start, query) {
            let origin = subject.id().origin();
            for node in subject.nodes().filter(|node| self.satisfies(node, query)) {
                let mut node = node.clone();
                node.origin = Some(origin.clone());
                out.push(node);
            }
        }
        out
    }

    pub fn primary_group(self, user: &User, query: &Query) -> String {
        let best = match self.config.primary_group_calculation {
            PrimaryGroupCalculation::Stored => None,
            PrimaryGroupCalculation::ParentsByWeight => {
                let mut best: Option<(&Group, i32)> = None;
                for node in Subject::User(user).nodes() {
                    if node.value
                        && let Some(group) =
                            node.group_name().and_then(|name| self.groups.get(name))
                        && self.satisfies(node, query)
                    {
                        let weight = self.weight(group).unwrap_or(0);
                        if best.is_none_or(|(_, best)| weight > best) {
                            best = Some((group, weight));
                        }
                    }
                }
                best.map(|(group, _)| group.name.clone())
            }
            PrimaryGroupCalculation::AllParentsByWeight => {
                let mut tree = self.tree(Subject::User(user), query);
                tree.sort_by_key(|subject| match subject {
                    Subject::User(_) => (true, std::cmp::Reverse((0, false))),
                    Subject::Group(group) => (
                        false,
                        std::cmp::Reverse(self.rank(group, Subject::User(user))),
                    ),
                });
                tree.into_iter().find_map(|subject| match subject {
                    Subject::Group(group) => Some(group.name.clone()),
                    Subject::User(_) => None,
                })
            }
        };
        best.unwrap_or_else(|| user.stored_primary_group().to_owned())
    }

    pub fn calculate(self, subject: Subject<'a>, query: &Query) -> CachedData {
        let nodes = self.resolve(subject, query);
        let config = self.config;
        let mut permissions: HashMap<String, Node> = HashMap::new();
        for node in &nodes {
            permissions
                .entry(node.key().to_lowercase())
                .or_insert_with(|| node.clone());
        }
        if config.apply_shorthand {
            for node in &nodes {
                if node.is_permission() && node.key().contains(['{', '(']) {
                    for key in shorthand::expand(node.key()).unwrap_or_default() {
                        permissions
                            .entry(key.to_lowercase())
                            .or_insert_with(|| node.clone());
                    }
                }
            }
        }
        let mut regexes = Vec::new();
        if config.apply_regex {
            let mut seen = HashSet::new();
            for node in &nodes {
                if let NodeKind::Regex(pattern) = node.kind()
                    && seen.insert(pattern)
                    && let Ok(regex) = Regex::new(&format!("^(?:{pattern})$"))
                {
                    regexes.push((regex, node.clone()));
                }
            }
        }
        CachedData {
            permissions,
            regexes,
            meta: self.meta(subject, &nodes, query),
            wildcards: config.apply_wildcards,
            sponge_wildcards: config.apply_sponge_wildcards,
            lookups: RefCell::default(),
        }
    }

    fn meta(self, subject: Subject<'a>, nodes: &[Node], query: &Query) -> MetaData {
        let mut out = MetaData::default();
        let mut seen = HashSet::new();
        let mut chat: Vec<&Node> = Vec::new();
        for node in nodes.iter().filter(|node| node.is_meta_or_chat_meta()) {
            if !seen.insert(node.key()) || !node.value {
                continue;
            }
            if let Some((key, value)) = node.as_meta() {
                out.meta
                    .entry(key.to_owned())
                    .or_default()
                    .push(value.to_owned());
            }
            if let Some((kind, priority, value)) = node.as_chat_meta() {
                let map = match kind {
                    ChatMetaType::Prefix => &mut out.prefixes,
                    ChatMetaType::Suffix => &mut out.suffixes,
                };
                map.entry(priority).or_insert_with(|| value.to_owned());
                chat.push(node);
            }
        }
        out.prefix = self.stack(&self.config.prefix_stack, ChatMetaType::Prefix, &chat);
        out.suffix = self.stack(&self.config.suffix_stack, ChatMetaType::Suffix, &chat);
        out.weight = self
            .tree(subject, query)
            .into_iter()
            .filter_map(|subject| match subject {
                Subject::Group(group) => self.weight(group),
                Subject::User(_) => None,
            })
            .max();
        if let Some(weight) = out.weight {
            out.meta
                .entry("weight".to_owned())
                .or_insert_with(|| vec![weight.to_string()]);
        }
        if let Subject::User(user) = subject {
            let primary = self.primary_group(user, query);
            out.meta
                .entry("primarygroup".to_owned())
                .or_insert_with(|| vec![primary.clone()]);
            out.primary_group = Some(primary);
        }
        out.selected = out
            .meta
            .iter()
            .filter_map(|(key, values)| {
                let how = self
                    .config
                    .meta_selection
                    .get(key)
                    .copied()
                    .unwrap_or(self.config.meta_selection_default);
                Some((key.clone(), select_meta(how, values)?.clone()))
            })
            .collect();
        out
    }

    fn stack(self, stack: &MetaStack, kind: ChatMetaType, nodes: &[&Node]) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        for element in &stack.format {
            let mut current: Option<(i32, &str)> = None;
            for node in nodes {
                let Some((_, priority, value)) =
                    node.as_chat_meta().filter(|(other, ..)| *other == kind)
                else {
                    continue;
                };
                let better = |lowest: bool| {
                    current.is_none_or(|(best, _)| {
                        if lowest {
                            priority < best
                        } else {
                            priority > best
                        }
                    })
                };
                if self.element_takes(element, node, &better) {
                    current = Some((priority, value));
                }
            }
            parts.extend(current.map(|(_, value)| value.to_owned()));
        }
        match stack.duplicates {
            Duplicates::RetainAll => {}
            Duplicates::FirstOnly => {
                let mut seen = HashSet::new();
                parts.retain(|part| seen.insert(part.clone()));
            }
            Duplicates::LastOnly => {
                let mut seen = HashSet::new();
                parts.reverse();
                parts.retain(|part| seen.insert(part.clone()));
                parts.reverse();
            }
        }
        (!parts.is_empty())
            .then(|| format!("{}{}{}", stack.start, parts.join(&stack.middle), stack.end))
    }

    /// Whether an element such as `highest_on_track_staff` takes this prefix
    fn element_takes(self, element: &str, node: &Node, better: &dyn Fn(bool) -> bool) -> bool {
        let element = element.to_lowercase();
        let (lowest, rest) = if let Some(rest) = element.strip_prefix("lowest") {
            (true, rest)
        } else if let Some(rest) = element.strip_prefix("highest") {
            (false, rest)
        } else {
            return false;
        };
        let group = node
            .origin
            .as_ref()
            .filter(|origin| origin.kind == HolderType::Group)
            .map(|origin| origin.name.as_str());
        let on_track = |name: &str| {
            self.tracks
                .get(name)
                .map(|track| group.is_some_and(|group| track.contains(group)))
        };
        let source = if rest.is_empty() {
            true
        } else if rest == "_own" {
            group.is_none()
        } else if rest == "_inherited" {
            group.is_some()
        } else if let Some(name) = rest.strip_prefix("_on_track_") {
            on_track(name) == Some(true)
        } else if let Some(name) = rest.strip_prefix("_not_on_track_") {
            on_track(name) == Some(false)
        } else if let Some(name) = rest.strip_prefix("_from_group_") {
            group == Some(name)
        } else if let Some(name) = rest.strip_prefix("_not_from_group_") {
            group != Some(name)
        } else {
            false
        };
        source && better(lowest)
    }
}

fn select_meta(how: MetaSelection, values: &[String]) -> Option<&String> {
    if values.len() < 2 || how == MetaSelection::Inheritance {
        return values.first();
    }
    let mut best: Option<(f64, &String)> = None;
    for value in values {
        let Ok(number) = value.trim().parse::<f64>() else {
            continue;
        };
        let better = best.is_none_or(|(best, _)| {
            if how == MetaSelection::HighestNumber {
                number > best
            } else {
                number < best
            }
        });
        if better {
            best = Some((number, value));
        }
    }
    best.map(|(_, value)| value).or_else(|| values.first())
}

const DIRECT: &str = "common.DirectProcessor";
const REGEX: &str = "common.RegexProcessor";
const WILDCARD: &str = "common.WildcardProcessor";
const SPONGE_WILDCARD: &str = "common.SpongeWildcardProcessor";

/// At most this many different permissions are remembered for one player and context
const MAX_LOOKUPS: usize = 4096;

impl CachedData {
    pub fn check(&self, permission: &str) -> CheckResult {
        let key = permission.to_lowercase();
        if let Some(result) = self.lookups.borrow().get(&key) {
            return result.clone();
        }
        let result = self.calculate(&key);
        let mut lookups = self.lookups.borrow_mut();
        if lookups.len() >= MAX_LOOKUPS {
            lookups.clear();
        }
        lookups.insert(key, result.clone());
        result
    }

    fn calculate(&self, key: &str) -> CheckResult {
        let found = |processor, node: &Node| CheckResult {
            result: Tristate::from_bool(node.value),
            processor: Some(processor),
            node: Some(node.clone()),
        };
        // Permissions of Puffkin look like `minecraft:command.gamemode`. The spelling with a dot,
        // which all guides for LuckPerms use, counts too
        let dotted = key.contains(':').then(|| key.replace(':', "."));
        let spellings = || std::iter::once(key).chain(dotted.as_deref());
        if let Some(node) = spellings().find_map(|key| self.permissions.get(key)) {
            return found(DIRECT, node);
        }
        for (regex, node) in &self.regexes {
            if spellings().any(|key| regex.is_match(key).unwrap_or(false)) {
                return found(REGEX, node);
            }
        }
        if self.wildcards {
            for (at, _) in key.rmatch_indices(['.', ':']) {
                for key in spellings() {
                    if let Some(node) = self.permissions.get(&format!("{}*", &key[..=at])) {
                        return found(WILDCARD, node);
                    }
                }
            }
            if let Some(node) = ["*", "'*'"]
                .iter()
                .find_map(|key| self.permissions.get(*key))
            {
                return found(WILDCARD, node);
            }
        }
        if self.sponge_wildcards {
            for (at, _) in key.rmatch_indices(['.', ':']) {
                for key in spellings() {
                    if let Some(node) = self.permissions.get(&key[..at]) {
                        return found(SPONGE_WILDCARD, node);
                    }
                }
            }
        }
        CheckResult::default()
    }
}

/// Remembers what was worked out until something changes
#[derive(Default)]
pub struct Cache(HashMap<HolderId, HashMap<Query, Arc<CachedData>>>);

/// More contexts than this for one player are not remembered
const MAX_QUERIES: usize = 32;

impl Cache {
    pub fn get(
        &mut self,
        world: World<'_>,
        subject: Subject<'_>,
        query: &Query,
    ) -> Arc<CachedData> {
        let of_holder = self.0.entry(subject.id()).or_default();
        if let Some(data) = of_holder.get(query) {
            return data.clone();
        }
        if of_holder.len() >= MAX_QUERIES {
            of_holder.clear();
        }
        let data = Arc::new(world.calculate(subject, query));
        of_holder.insert(query.clone(), data.clone());
        data
    }

    pub fn forget(&mut self, holder: &HolderId) {
        self.0.remove(holder);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Whether this is the group that nobody can delete
pub fn is_default_group(name: &str) -> bool {
    name.eq_ignore_ascii_case(DEFAULT_GROUP)
}

#[cfg(test)]
mod tests {
    use super::super::holder::Holder;
    use super::*;

    struct Fixture {
        config: Config,
        groups: BTreeMap<String, Group>,
        tracks: BTreeMap<String, Track>,
        user: User,
    }

    impl Fixture {
        fn new(groups: &[(&str, &[&str])], user: &[&str]) -> Self {
            let groups = groups.iter().map(|(name, keys)| {
                let mut group = Group::new(name);
                group.nodes.replace(keys.iter().map(|key| read(key)));
                (group.name.clone(), group)
            });
            let mut player = User::new("c1d60c50-70b5-4722-8057-87767557e50d");
            for key in user {
                player.set_node(read(key));
            }
            Self {
                config: Config::default(),
                groups: groups.collect(),
                tracks: BTreeMap::new(),
                user: player,
            }
        }

        fn data(&self, contexts: ContextSet) -> CachedData {
            World {
                config: &self.config,
                groups: &self.groups,
                tracks: &self.tracks,
            }
            .calculate(Subject::User(&self.user), &Query::contextual(contexts))
        }

        fn check(&self, permission: &str) -> Tristate {
            self.data(ContextSet::default()).check(permission).result
        }
    }

    /// `-some.permission server=x`
    fn read(input: &str) -> Node {
        let mut parts = input.split_whitespace();
        let key = parts.next().unwrap();
        let contexts = parts.filter_map(|part| part.split_once('='));
        Node::new(key.trim_start_matches('-'))
            .value(!key.starts_with('-'))
            .contexts(contexts.collect())
    }

    #[test]
    fn groups_pass_on_their_permissions() {
        let f = Fixture::new(
            &[
                ("default", &["a.default", "x"]),
                ("mod", &["group.default", "a.mod", "-x"]),
                ("admin", &["group.mod", "weight.10", "x"]),
            ],
            &["group.mod"],
        );
        assert_eq!(f.check("a.default"), Tristate::True);
        assert_eq!(f.check("A.Mod"), Tristate::True);
        assert_eq!(f.check("a.admin"), Tristate::Undefined);
        assert_eq!(f.check("group.default"), Tristate::True);
    }

    #[test]
    fn the_higher_weight_wins() {
        let mut f = Fixture::new(
            &[
                ("low", &["-x", "weight.1"]),
                ("high", &["x", "weight.5"]),
                ("default", &[]),
            ],
            &["group.low", "group.high"],
        );
        assert_eq!(f.check("x"), Tristate::True);
        assert_eq!(
            f.data(ContextSet::default()).meta.primary_group.as_deref(),
            Some("high")
        );
        f.config.group_weights.insert("default".into(), 50);
        f.user.unset_node(&Node::new("group.high"));
        assert_eq!(f.check("x"), Tristate::False);
    }

    #[test]
    fn wildcards_regex_and_shorthand_count() {
        let f = Fixture::new(
            &[],
            &[
                "a.b.*",
                "-a.b.c",
                "r=z\\.\\d+",
                "s.{x,y}",
                "minecraft.command.*",
            ],
        );
        assert_eq!(f.check("a.b.d.e"), Tristate::True);
        assert_eq!(f.check("a.b.c"), Tristate::False);
        assert_eq!(f.check("a.x"), Tristate::Undefined);
        assert_eq!(f.check("z.12"), Tristate::True);
        assert_eq!(f.check("z.1a"), Tristate::Undefined);
        assert_eq!(f.check("s.y"), Tristate::True);
        assert_eq!(f.check("minecraft:command.gamemode"), Tristate::True);
        let f = Fixture::new(&[], &["*", "minecraft:command.stop", "-some:*"]);
        assert_eq!(f.check("minecraft:command.stop"), Tristate::True);
        assert_eq!(f.check("some:thing"), Tristate::False);
        let check = f.data(ContextSet::default()).check("any.thing");
        assert_eq!(check.processor, Some(WILDCARD));
        assert_eq!(check.node.unwrap().key(), "*");
    }

    #[test]
    fn contexts_decide() {
        let f = Fixture::new(
            &[("vip", &["fly server=lobby", "home"])],
            &["-home world=nether", "group.vip server=lobby"],
        );
        let lobby = ContextSet::default().with("server", "lobby");
        assert_eq!(f.check("home"), Tristate::Undefined);
        assert_eq!(f.data(lobby.clone()).check("fly").result, Tristate::True);
        assert_eq!(f.data(lobby.clone()).check("home").result, Tristate::True);
        let nether = lobby.with("world", "nether");
        assert_eq!(f.data(nether).check("home").result, Tristate::False);
    }

    #[test]
    fn groups_that_inherit_each_other_end() {
        let f = Fixture::new(
            &[("a", &["group.b", "one"]), ("b", &["group.a", "two"])],
            &["group.a"],
        );
        assert_eq!(f.check("two"), Tristate::True);
        assert_eq!(f.check("one"), Tristate::True);
    }

    #[test]
    fn prefixes_stack() {
        let mut f = Fixture::new(
            &[
                ("admin", &["prefix.100.Admin", "suffix.1.!", "meta.homes.5"]),
                ("vip", &["prefix.50.Vip", "meta.homes.9"]),
            ],
            &["group.admin", "group.vip", "prefix.10.Me"],
        );
        let meta = f.data(ContextSet::default()).meta;
        assert_eq!(meta.prefix.as_deref(), Some("Admin"));
        assert_eq!(meta.suffix.as_deref(), Some("!"));
        assert_eq!(meta.selected["homes"], "5");
        f.tracks.insert(
            "donor".into(),
            Track {
                name: "donor".into(),
                groups: vec!["vip".into()],
            },
        );
        f.config.prefix_stack.format =
            ["highest_own", "highest_on_track_donor", "highest", "lowest"]
                .map(str::to_owned)
                .into();
        f.config.prefix_stack.start = "[".into();
        f.config.prefix_stack.end = "]".into();
        f.config
            .meta_selection
            .insert("homes".into(), MetaSelection::HighestNumber);
        let meta = f.data(ContextSet::default()).meta;
        assert_eq!(meta.prefix.as_deref(), Some("[Me Vip Admin]"));
        assert_eq!(meta.selected["homes"], "9");
    }
}
