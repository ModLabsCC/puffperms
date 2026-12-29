//! Placeholders such as `%puffperms_prefix%`, with the names and answers of those from LuckPerms.

use crate::app::App;
use crate::chat::{escape, to_mini_message};
use crate::core::engine::{Query, Subject};

pub const NAMES: [&str; 9] = [
    "prefix",
    "suffix",
    "meta",
    "primary_group_name",
    "groups",
    "inherited_groups",
    "in_group",
    "inherits_group",
    "check_permission",
];

/// What somebody on the server sees for a placeholder, as `MiniMessage`. The argument is what
/// comes after its name, as in `%puffperms_meta_max-homes%`
pub fn value(app: &App, id: &str, name: &str, argument: Option<&str>) -> Option<String> {
    let (contexts, data) = app.current(id)?;
    let meta = &data.meta;
    let text = |value: Option<&String>| value.map(|it| to_mini_message(it)).unwrap_or_default();
    // Names of groups, and how they are shown
    let groups = |all: bool| -> Vec<(String, String)> {
        let Some(user) = app.loaded_user(id) else {
            return Vec::new();
        };
        let query = Query::contextual(contexts.clone());
        app.with_world(|world| {
            let groups = if all {
                world.tree(Subject::User(&user), &query)
            } else {
                world.parents_of(&user, &query)
            };
            let group = |subject: Subject<'_>| match subject {
                Subject::Group(group) => {
                    let shown = world.display_name(group);
                    Some((group.name.clone(), shown.unwrap_or(group.name.clone())))
                }
                Subject::User(_) => None,
            };
            groups.into_iter().filter_map(group).collect()
        })
    };
    let list = |groups: Vec<(String, String)>| {
        let shown: Vec<String> = groups.iter().map(|(_, shown)| escape(shown)).collect();
        shown.join(", ")
    };
    let is_in = |groups: Vec<(String, String)>, name: &str| {
        yes_or_no(groups.iter().any(|(id, _)| id.eq_ignore_ascii_case(name)))
    };
    Some(match (name, argument) {
        ("prefix", None) => text(meta.prefix.as_ref()),
        ("suffix", None) => text(meta.suffix.as_ref()),
        ("meta", Some(key)) => text(meta.selected.get(&key.to_lowercase())),
        ("primary_group_name", None) => {
            let name = meta.primary_group.as_deref().unwrap_or_default();
            let shown = app
                .group(name)
                .and_then(|group| app.with_world(|world| world.display_name(&group)));
            escape(shown.as_deref().unwrap_or(name))
        }
        ("groups", None) => list(groups(false)),
        ("inherited_groups", None) => list(groups(true)),
        ("in_group", Some(name)) => is_in(groups(false), name),
        ("inherits_group", Some(name)) => is_in(groups(true), name),
        ("check_permission", Some(permission)) => {
            yes_or_no(data.check(permission).result.as_bool())
        }
        _ => return None,
    })
}

fn yes_or_no(value: bool) -> String {
    if value { "yes" } else { "no" }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::run;
    use crate::testing::{BOB, Server};

    #[test]
    fn every_placeholder_has_a_value() {
        run(async {
            let server = Server::start("commands-rate-limit: false").await;
            let of_bob = |name, argument| value(&server.app, BOB, name, argument);
            assert_eq!(of_bob("prefix", None).as_deref(), Some(""));
            for line in [
                "creategroup staff",
                "creategroup admin",
                "group staff permission set shop.use true",
                "group admin parent add staff",
                "group admin setdisplayname <Boss>",
                "group admin setweight 10",
                "group admin meta setprefix 5 \"&c[A] \"",
                "group admin meta setsuffix 5 \"<gold>*\"",
                "group admin meta set max-homes 5",
                "user Bob parent add admin",
                "user Bob parent switchprimarygroup admin",
            ] {
                server.run(line).await;
            }
            for (name, argument, expected) in [
                ("prefix", None, Some("<reset><red>[A] ")),
                ("suffix", None, Some("<gold>*")),
                ("meta", Some("Max-Homes"), Some("5")),
                ("meta", Some("other"), Some("")),
                ("primary_group_name", None, Some("\\<Boss>")),
                ("groups", None, Some("\\<Boss>, default")),
                ("inherited_groups", None, Some("\\<Boss>, staff, default")),
                ("in_group", Some("Admin"), Some("yes")),
                ("in_group", Some("staff"), Some("no")),
                ("inherits_group", Some("staff"), Some("yes")),
                ("check_permission", Some("shop.use"), Some("yes")),
                ("check_permission", Some("shop.admin"), Some("no")),
                ("prefix", Some("x"), None),
                ("meta", None, None),
            ] {
                let value = of_bob(name, argument);
                assert_eq!(value.as_deref(), expected, "{name} {argument:?}");
            }
            assert_eq!(value(&server.app, "nobody", "prefix", None), None);
        });
    }
}
