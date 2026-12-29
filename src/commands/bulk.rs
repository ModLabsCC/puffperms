//! `/lp bulkupdate`: changes or deletes many permissions at once.

use std::cell::RefCell;
use std::collections::HashMap;

use super::{Call, Outcome, Stop};
use crate::app::tidy;
use crate::core::holder::Holder;
use crate::core::node::Node;
use crate::core::random;
use crate::core::time;
use crate::messages as m;

/// `==`, `!=`, `~~` and `!~`. In the last two, `%` stands for anything and `_` for one character
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    NotEqual,
    Similar,
    NotSimilar,
}

impl Comparison {
    pub fn parse(input: &str) -> Option<Self> {
        Some(match input {
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            "~~" => Self::Similar,
            "!~" => Self::NotSimilar,
            _ => return None,
        })
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::Similar => "~~",
            Self::NotSimilar => "!~",
        }
    }

    pub fn takes(self, value: &str, wanted: &str) -> bool {
        match self {
            Self::Equal => value.eq_ignore_ascii_case(wanted),
            Self::NotEqual => !value.eq_ignore_ascii_case(wanted),
            Self::Similar => is_like(value, wanted),
            Self::NotSimilar => !is_like(value, wanted),
        }
    }

    fn sql(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::NotEqual => "!=",
            Self::Similar => "LIKE",
            Self::NotSimilar => "NOT LIKE",
        }
    }
}

/// `LIKE` of SQL
fn is_like(value: &str, pattern: &str) -> bool {
    let value: Vec<char> = value.to_lowercase().chars().collect();
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let (mut v, mut p) = (0, 0);
    // Where the last `%` was, and what it stands for so far
    let mut star: Option<(usize, usize)> = None;
    while v < value.len() {
        if pattern.get(p) == Some(&'%') {
            star = Some((p, v));
            p += 1;
        } else if pattern.get(p).is_some_and(|&c| c == '_' || c == value[v]) {
            v += 1;
            p += 1;
        } else if let Some((at, from)) = star {
            star = Some((at, from + 1));
            v = from + 1;
            p = at + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '%')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Permission,
    Server,
    World,
}

impl Field {
    fn parse(input: &str) -> Option<Self> {
        Some(match input.to_lowercase().as_str() {
            "permission" => Self::Permission,
            "server" => Self::Server,
            "world" => Self::World,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Server => "server",
            Self::World => "world",
        }
    }

    fn of(self, node: &Node) -> &str {
        match self {
            Self::Permission => node.key(),
            _ => {
                let values = node.contexts.values(self.name());
                values.first().copied().unwrap_or("global")
            }
        }
    }

    fn change(self, node: &Node, value: &str) -> Node {
        if self == Self::Permission {
            return Node::new(value)
                .value(node.value)
                .expiry(node.expiry)
                .contexts(node.contexts.clone());
        }
        let mut contexts = node.contexts.clone();
        contexts.remove_key(self.name());
        if value != "global" {
            contexts.add(self.name(), value);
        }
        node.clone().contexts(contexts)
    }
}

/// What to do with which nodes
#[derive(Clone, Debug)]
struct Update {
    users: bool,
    groups: bool,
    /// None deletes them
    change: Option<(Field, String)>,
    filters: Vec<(Field, Comparison, String)>,
    count: bool,
}

#[derive(Default)]
struct Counted {
    nodes: usize,
    users: usize,
    groups: usize,
}

const CONFIRM_SECONDS: i64 = 30;

/// Updates that nobody confirmed yet
#[derive(Default)]
pub struct Waiting(RefCell<HashMap<String, (i64, Update)>>);

impl Waiting {
    fn put(&self, update: Update) -> String {
        let mut waiting = self.0.borrow_mut();
        let now = time::now();
        waiting.retain(|_, (until, _)| *until > now);
        let number = u16::from_le_bytes(random::bytes::<2>()) % 10_000;
        let id = format!("{number:04}");
        waiting.insert(id.clone(), (now + CONFIRM_SECONDS, update));
        id
    }

    fn take(&self, id: &str) -> Option<Update> {
        let (until, update) = self.0.borrow_mut().remove(id)?;
        (until > time::now()).then_some(update)
    }
}

impl Update {
    fn takes(&self, node: &Node) -> bool {
        self.filters
            .iter()
            .all(|(field, comparison, wanted)| comparison.takes(field.of(node), wanted))
    }

    /// Changes a user or a group. Says how many nodes are different
    fn apply(&self, holder: &mut impl Holder) -> usize {
        let nodes = holder.nodes().to_vec();
        let mut count = 0;
        let changed: Vec<Node> = nodes
            .into_iter()
            .filter_map(|node| {
                if !self.takes(&node) {
                    return Some(node);
                }
                let result = self
                    .change
                    .as_ref()
                    .map(|(field, value)| field.change(&node, value));
                count += usize::from(result.as_ref() != Some(&node));
                result
            })
            .collect();
        if count > 0 {
            holder.nodes_mut().replace(changed);
        }
        count
    }

    /// Shows people who know SQL what is about to happen
    fn sql(&self) -> String {
        let table = match (self.users, self.groups) {
            (true, false) => "users",
            (false, true) => "groups",
            _ => "all",
        };
        let mut out = match &self.change {
            Some((field, value)) => format!("UPDATE {table} SET {}='{value}'", field.name()),
            None => format!("DELETE FROM {table}"),
        };
        for (at, (field, comparison, value)) in self.filters.iter().enumerate() {
            out += if at == 0 { " WHERE " } else { " AND " };
            out += &format!("{} {} '{value}'", field.name(), comparison.sql());
        }
        out
    }

    async fn run(&self, call: &Call<'_>) -> Result<Counted, String> {
        let app = call.app;
        let mut counted = Counted::default();
        if self.users {
            for before in app.storage.users.all_users().await? {
                let mut user = before.clone();
                let nodes = self.apply(&mut user);
                if nodes > 0 {
                    tidy(&mut user);
                    app.storage.users.save_user(&before, &user).await?;
                    counted.nodes += nodes;
                    counted.users += 1;
                }
            }
        }
        if self.groups {
            for before in app.storage.groups.load_groups().await? {
                let mut group = before.clone();
                let nodes = self.apply(&mut group);
                if nodes > 0 {
                    app.storage.groups.save_group(&before, &group).await?;
                    counted.nodes += nodes;
                    counted.groups += 1;
                }
            }
        }
        app.sync().await?;
        if app.messages.is_some() && app.config().auto_push_updates {
            app.push_update().await?;
        }
        Ok(counted)
    }
}

fn parse(call: &mut Call) -> Result<Update, Stop> {
    let count = !call.args.remove_flag("-s");
    let kind = call.args.get(0)?.to_lowercase();
    let (users, groups) = match kind.as_str() {
        "all" => (true, true),
        "users" => (true, false),
        "groups" => (false, true),
        _ => return Err(m::bulk_update_invalid_data_type().into()),
    };
    let (change, first) = match call.args.get(1)?.to_lowercase().as_str() {
        "delete" => (None, 2),
        "update" => {
            let field = Field::parse(&call.args.get(2)?).ok_or(Stop::Usage)?;
            (Some((field, call.args.get(3)?)), 4)
        }
        _ => return Err(Stop::Usage),
    };
    let mut filters = Vec::new();
    for constraint in call.args.from(first) {
        let parts: Vec<&str> = constraint.split(' ').collect();
        let wrong = || Stop::Say(m::bulk_update_invalid_constraint(&constraint));
        let [field, comparison, value] = parts[..] else {
            return Err(wrong());
        };
        let field = Field::parse(field).ok_or_else(wrong)?;
        let comparison = Comparison::parse(comparison)
            .ok_or_else(|| Stop::Say(m::bulk_update_invalid_comparison(comparison)))?;
        filters.push((field, comparison, value.to_owned()));
    }
    Ok(Update {
        users,
        groups,
        change,
        filters,
        count,
    })
}

pub async fn run(call: &mut Call<'_>) -> Outcome {
    let config = call.config();
    if config.disable_bulkupdate {
        return Err(m::bulk_update_disabled().into());
    }
    if !call.sender.is_console() {
        return Err(m::bulk_update_must_use_console().into());
    }
    let waiting = &call.app.kept.bulk;
    let update = if call.args.len() == 2 && call.args.get(0)?.eq_ignore_ascii_case("confirm") {
        let id = call.args.get(1)?;
        let update = waiting.take(&id);
        update.ok_or_else(|| Stop::Say(m::bulk_update_unknown_id(&id)))?
    } else {
        let update = parse(call)?;
        if !config.skip_bulkupdate_confirmation {
            call.tell(m::bulk_update_queued(&update.sql()));
            let id = waiting.put(update);
            call.tell(m::bulk_update_confirm(call.label, &id));
            return Ok(());
        }
        update
    };
    call.tell(m::bulk_update_starting());
    let counted = update.run(call).await;
    let counted = counted.map_err(|error| Stop::Failed(error, m::bulk_update_failure()))?;
    call.tell(m::bulk_update_success());
    if update.count {
        call.tell(m::bulk_update_statistics(
            counted.nodes,
            counted.users,
            counted.groups,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_are_those_of_sql() {
        for (value, pattern, wanted) in [
            ("minecraft.command.give", "minecraft.%", true),
            ("minecraft.command.give", "%give", true),
            ("minecraft.command.give", "%command%", true),
            ("minecraft.command.give", "command%", false),
            ("abc", "a_c", true),
            ("abbc", "a_c", false),
            ("ABC", "abc", true),
            ("a.b", "a%b%", true),
            ("aXbXb", "a%b", true),
            ("", "%", true),
            ("", "", true),
            ("a", "", false),
        ] {
            assert_eq!(is_like(value, pattern), wanted, "{value} {pattern}");
        }
        assert!(Comparison::NotSimilar.takes("a.b", "c%"));
        assert!(Comparison::NotEqual.takes("a", "b") && !Comparison::NotEqual.takes("a", "A"));
    }
}
