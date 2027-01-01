//! What other plugins can ask, with `ipc::send_ipc_message("puffperms", …)`.

use std::rc::Rc;

use serde_json::{Value, json};

use crate::app::{App, tidy};
use crate::core::engine::{CachedData, Query, Subject, Tristate};
use crate::core::holder::User;
use crate::core::random::parse_uuid;
use crate::verbose::{self, What};

/// Answers a question, which is JSON:
///
/// - `{"player": "Bob"}` gives prefix, suffix, groups, their highest weight and all meta values
/// - `{"player": "Bob", "permission": "some.permission"}` gives `value`: true, false, or null if
///   nobody set it
/// - `{"player": "Bob", "meta": "max-homes"}` gives `value`, which is a text or null
///
/// The player can also be a UUID, and does not have to be online
pub async fn answer(app: &Rc<App>, message: &[u8]) -> Result<Vec<u8>, String> {
    let question: Value =
        serde_json::from_slice(message).map_err(|error| format!("this is not JSON: {error}"))?;
    let player = question["player"].as_str().ok_or("\"player\" is missing")?;
    let id = match (parse_uuid(player), app.online(player)) {
        (Some(id), _) => id,
        (None, Some(player)) => player.id,
        (None, None) => app
            .storage
            .names
            .player_id(player)
            .await?
            .ok_or_else(|| format!("nobody knows {player}"))?,
    };
    let answer = match (&question["permission"], &question["meta"]) {
        (Value::Null, Value::Null) => about(app, &id).await?,
        (Value::String(permission), Value::Null) => permission_of(app, &id, permission).await?,
        (Value::Null, Value::String(key)) => meta_of(app, &id, key).await?,
        _ => return Err("only one of \"permission\" and \"meta\", as a text".to_owned()),
    };
    Ok(answer.to_string().into_bytes())
}

async fn meta_of(app: &Rc<App>, id: &str, key: &str) -> Result<Value, String> {
    let key = key.to_lowercase();
    let value = about(app, id).await?["meta"][&key].take();
    if app.verbose.is_on() {
        let text = value.as_str().map(str::to_owned);
        app.record(verbose::PLUGIN, id, What::Meta(key, text));
    }
    Ok(json!({ "value": value }))
}

async fn permission_of(app: &Rc<App>, id: &str, permission: &str) -> Result<Value, String> {
    let result = if app.loaded_user(id).is_some() {
        let result = app.check(id, permission);
        app.record_check(verbose::PLUGIN, id, permission, &result);
        result
    } else {
        let user = app.load_user(id).await?;
        let query = Query::contextual(app.static_contexts());
        app.data(Subject::User(&user), &query).check(permission)
    };
    Ok(json!({ "value": match result.result {
        Tristate::True => Some(true),
        Tristate::False => Some(false),
        Tristate::Undefined => None,
    } }))
}

async fn about(app: &Rc<App>, id: &str) -> Result<Value, String> {
    if let Some(user) = app.loaded_user(id)
        && let Some((contexts, data)) = app.current(id)
    {
        let query = Query::contextual(contexts);
        return Ok(describe(app, &user, &query, &data));
    }
    let mut user = app.load_user(id).await?;
    tidy(&mut user);
    let query = Query::contextual(app.static_contexts());
    let data = app.data(Subject::User(&user), &query);
    Ok(describe(app, &user, &query, &data))
}

fn describe(app: &App, user: &User, query: &Query, data: &CachedData) -> Value {
    let (groups, weight) = app.with_world(|world| {
        let tree = world.tree(Subject::User(user), query);
        let groups = tree.iter().filter_map(|subject| match subject {
            Subject::Group(group) => Some(group),
            Subject::User(_) => None,
        });
        let weight = groups.clone().filter_map(|group| world.weight(group)).max();
        let names: Vec<String> = groups.map(|group| group.name.clone()).collect();
        (names, weight)
    });
    json!({
        "uuid": user.id,
        "name": user.username,
        "prefix": data.meta.prefix,
        "suffix": data.meta.suffix,
        "primary_group": data.meta.primary_group,
        "groups": groups,
        "weight": weight,
        "meta": data.meta.selected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::run;
    use crate::testing::{BOB, EVE, Server};

    #[test]
    fn other_plugins_ask() {
        run(async {
            let server = Server::start("commands-rate-limit: false").await;
            server.run("creategroup vip").await;
            server.run("group vip meta setprefix 5 \"&a[VIP] \"").await;
            server.run("group vip permission set shop.use true").await;
            server.run("group vip meta set max-homes 5").await;
            server.run("user Bob parent add vip").await;
            server.run("user Eve permission set shop.use false").await;
            let ask = async |question: Value| {
                let answer = answer(&server.app, question.to_string().as_bytes()).await;
                answer.map(|answer| serde_json::from_slice::<Value>(&answer).unwrap())
            };
            let bob = ask(json!({ "player": "bob" })).await.unwrap();
            assert_eq!(bob["uuid"], BOB);
            assert_eq!(bob["prefix"], "&a[VIP] ");
            assert_eq!(bob["groups"], json!(["default", "vip"]));
            assert_eq!(bob["suffix"], Value::Null);
            // Only the highest weight counts, also one that comes from the group of a group
            assert_eq!(bob["weight"], Value::Null);
            server.run("creategroup staff").await;
            server.run("group staff setweight 50").await;
            server.run("group vip parent add staff").await;
            server.run("group vip setweight 10").await;
            let bob = ask(json!({ "player": "Bob" })).await.unwrap();
            assert_eq!(bob["weight"], 50);
            for (player, permission, value) in [
                (BOB, "shop.use", json!(true)),
                ("Eve", "shop.use", json!(false)),
                (EVE, "shop.admin", Value::Null),
            ] {
                let answer = ask(json!({ "player": player, "permission": permission })).await;
                assert_eq!(answer.unwrap()["value"], value);
            }
            for (key, value) in [("Max-Homes", json!("5")), ("other", Value::Null)] {
                let answer = ask(json!({ "player": "Bob", "meta": key })).await;
                assert_eq!(answer.unwrap()["value"], value);
            }
            assert!(ask(json!({ "player": "Nobody" })).await.is_err());
            assert!(ask(json!({ "permission": "a" })).await.is_err());
            assert!(super::answer(&server.app, b"hello").await.is_err());
        });
    }
}
