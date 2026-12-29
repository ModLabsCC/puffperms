//! The commands that need the website, with a small website of our own.

use serde_json::{Value, json};

use super::tests::has;
use crate::app::Host;
use crate::storage::tests::run;
use crate::testing::{BOB, Browser, EVE, Server, Website, until};
use crate::web::crypto::Key;

/// The code at the end of the last address in an answer
fn code(answer: &str) -> String {
    let start = answer.rfind("https://luckperms.net/").expect(answer);
    let url = answer[start..].split_whitespace().next().unwrap();
    url.rsplit('/').next().unwrap().to_owned()
}

fn holder<'a>(session: &'a Value, id: &str) -> &'a Value {
    let holders = session["permissionHolders"].as_array().unwrap();
    holders.iter().find(|holder| holder["id"] == id).unwrap()
}

#[test]
fn changes_come_back_with_a_command() {
    run(async {
        let site = Website::open().await;
        let server = Server::start(&site.config()).await;
        for line in [
            "creategroup admin 100 Boss",
            "createtrack staff",
            "track staff append default",
            "group admin permission set a.b true server=x",
            "user Eve parent add admin",
            "user Eve permission set old",
        ] {
            server.run(line).await;
        }
        let answer = server.run("editor").await;
        has(&answer, &["Preparing a new editor session"]);
        let first = code(&answer);
        let session = site.get(&first);
        let holders = session["permissionHolders"].as_array().unwrap();
        let ids: Vec<&str> = holders
            .iter()
            .map(|it| it["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["admin", "default", EVE, BOB]);
        assert_eq!(holders[0]["displayName"], "Boss");
        assert_eq!(holders[2]["displayName"], "Eve");
        let nodes = holders[0]["nodes"].as_array().unwrap();
        assert!(nodes.contains(&json!({
            "type": "permission", "key": "a.b", "value": true, "context": { "server": "x" },
        })));
        assert_eq!(session["tracks"][0]["groups"], json!(["default"]));
        let known = session["knownPermissions"].as_array().unwrap();
        assert!(known.contains(&"minecraft:command.give".into()));
        assert_eq!(session["metadata"]["uploader"]["name"], "Console");
        assert_eq!(session["metadata"]["commandAlias"], "lp");
        let contexts = &session["potentialContexts"];
        assert_eq!(contexts["world"], json!(["overworld", "the_nether"]));

        // Somebody changes the same user on the server and on the website
        server.run("user Eve permission set new").await;
        let mut nodes = holder(&session, EVE)["nodes"].as_array().unwrap().clone();
        nodes.retain(|node| node["key"] != "old");
        nodes.push(json!({ "type": "permission", "key": "from.web", "value": false }));
        let edited = site.put(json!({
            "sessionId": first,
            "changes": [
                { "type": "user", "id": EVE, "nodes": nodes },
                { "type": "group", "id": "vip", "nodes": [{ "key": "vip.x", "value": true }] },
                { "type": "group", "id": "bad name!", "nodes": [] },
                { "type": "track", "id": "staff", "groups": ["default", "vip"] },
                { "type": "track", "id": "fresh", "groups": ["vip"] },
            ],
            "groupDeletions": ["admin", "default"],
        }));
        let answer = server.run(&format!("applyedits {edited}")).await;
        has(
            &answer,
            &[
                "Eve",
                "1 addition and 1 deletion",
                "from.web",
                "old",
                "staff",
                "bad name!",
            ],
        );
        let eve = server.app.load_user(EVE).await.unwrap();
        let keys: Vec<&str> = eve.nodes.iter().map(|node| node.key()).collect();
        assert_eq!(keys, ["from.web", "new", "group.admin", "group.default"]);
        assert!(server.app.group("vip").is_some());
        assert!(server.app.group("admin").is_none());
        assert_eq!(
            server.app.track("staff").unwrap().groups,
            ["default", "vip"]
        );
        assert!(server.app.track("fresh").is_some());

        // Not twice, except if somebody wants that
        let answer = server.run(&format!("applyedits {edited}")).await;
        has(&answer, &["already been applied"]);
        let answer = server.run(&format!("applyedits {edited} --force")).await;
        assert!(!answer.contains("already been applied"), "{answer}");
        server.app.stop().await;
        has(
            &server.run("log userhistory Eve").await,
            &["webeditor add from.web false", "webeditor remove old true"],
        );
        has(&server.run("applyedits ../x").await, &["../x"]);
        has(&server.run("applyedits unknown1").await, &["404"]);
    });
}

#[test]
fn an_open_page_saves_by_itself() {
    run(async {
        let site = Website::open().await;
        let server = Server::start(&site.config()).await;
        server.host.set_op(BOB, true);
        let bob = Some(BOB);
        let answer = server.run_as(bob, "user Eve editor").await;
        let first = code(&answer);
        let session = site.get(&first);
        assert_eq!(session["permissionHolders"].as_array().unwrap().len(), 1);

        // A stranger who found the address
        let browser = Browser::open(&site, &session, Key::random()).await;
        browser
            .say(json!({ "type": "change-request", "code": "abc" }))
            .await;
        until(|| server.said("log").contains("the signature is wrong")).await;

        browser.hello("ab12-cd34", &first).await;
        assert_eq!(
            browser.hear().await,
            json!({ "type": "hello-reply", "nonce": "ab12-cd34", "state": "untrusted" })
        );
        until(|| server.said(BOB).contains("Firefox on Linux")).await;
        let answer = server.run_as(bob, "trusteditor wrong").await;
        has(&answer, &["trust"]);
        let answer = server.run_as(bob, "trusteditor ab12-cd34").await;
        assert!(!answer.is_empty());
        let trusted = json!({ "type": "hello-reply", "nonce": "ab12-cd34", "state": "trusted" });
        assert_eq!(browser.hear().await, trusted);
        browser.say(json!({ "type": "connected" })).await;
        browser.say(json!({ "type": "ping" })).await;
        assert_eq!(browser.hear().await, json!({ "type": "pong", "ok": true }));

        // Save
        let edited = site.put(json!({
            "sessionId": first,
            "changes": [{ "type": "user", "id": EVE, "nodes": [
                { "key": "group.default", "value": true }, { "key": "live.x", "value": true },
            ]}],
        }));
        browser
            .say(json!({ "type": "change-request", "code": edited }))
            .await;
        let accepted = json!({ "type": "change-response", "state": "accepted" });
        assert_eq!(browser.hear().await, accepted);
        let applied = browser.hear().await;
        assert_eq!(applied["state"], "applied");
        has(&server.said(BOB), &["live.x"]);
        let second = applied["newSessionCode"].as_str().unwrap().to_owned();
        let session = site.get(&second);
        assert_eq!(holder(&session, EVE)["nodes"][0]["key"], "live.x");
        let eve = server.app.load_user(EVE).await.unwrap();
        assert_eq!(eve.nodes.len(), 2);

        // Another browser cannot take over, and the old session is over
        let other = Browser::open(&site, &site.get(&first), Key::random()).await;
        other.hello("xx-yy", &second).await;
        assert_eq!(other.hear().await["state"], "rejected");
        browser.hello("zz-zz", &first).await;
        assert_eq!(other.hear().await["state"], "invalid");
        assert_eq!(browser.hear().await["state"], "rejected");
        assert_eq!(browser.hear().await["state"], "invalid");

        // Next time, the browser is known
        let answer = server.run_as(bob, "group default editor").await;
        let third = code(&answer);
        let session = site.get(&third);
        let again = Browser::open(&site, &session, browser.key).await;
        again.hello("n-1", &third).await;
        assert_eq!(again.hear().await["state"], "accepted");
        server.app.stop().await;
        assert_eq!(again.hear().await, json!({ "type": "pong", "ok": false }));
    });
}

#[test]
fn the_console_trusts_a_browser() {
    run(async {
        let site = Website::open().await;
        let server = Server::start(&site.config()).await;
        for state in ["untrusted", "accepted"] {
            server.run("createtrack staff").await;
            server.run("track staff append default").await;
            let code = code(&server.run("track staff editor").await);
            let key = std::fs::read_to_string(server.folder.join("key")).ok();
            let key = key.map_or_else(Key::random, |key| Key::from_test(&key));
            std::fs::write(server.folder.join("key"), key.for_test()).unwrap();
            let browser = Browser::open(&site, &site.get(&code), key).await;
            browser.hello("a-b", &code).await;
            assert_eq!(browser.hear().await["state"], state);
            if state == "untrusted" {
                server.run("trusteditor a-b").await;
                assert_eq!(browser.hear().await["state"], "trusted");
            }
        }
        let file = std::fs::read_to_string(server.folder.join("editor-keystore.json")).unwrap();
        assert!(file.contains("consoleKeys"));
    });
}

#[test]
fn verbose_and_tree() {
    run(async {
        let site = Website::open().await;
        let server = Server::start(&site.config()).await;
        server
            .run("group default permission set minecraft:command.*")
            .await;
        has(&server.run("verbose on (").await, &["("]);
        has(&server.run("verbose on minecraft:").await, &["minecraft:"]);
        server.check(BOB, "minecraft:command.give");
        server.check(BOB, "other");
        until(|| server.said("console").contains("minecraft:command.give")).await;
        assert!(!server.said("console").contains("other"));
        let url = code(&server.run("verbose upload").await);
        let data = site.get(&url);
        assert_eq!(
            data["metadata"]["count"],
            json!({ "matched": 1, "total": 2 })
        );
        let event = &data["data"][0];
        assert_eq!(event["who"]["uuid"], BOB);
        assert_eq!(event["result"], "true");
        let info = &event["resultInfo"];
        assert_eq!(info["node"]["key"], "minecraft:command.*");
        assert_eq!(
            info["node"]["metadata"]["inheritanceOrigin"]["name"],
            "default"
        );
        assert!(
            !server.app.verbose.is_on() || server.app.verbose.stop(&server.sender(None)).is_none()
        );

        let answer = server.run("verbose command Bob /give x").await;
        has(&answer, &["minecraft:command.give"]);
        assert_eq!(
            *server.host.ran.borrow(),
            [(BOB.to_owned(), "give x".to_owned())]
        );
        has(&server.run("verbose command me x").await, &["me"]);

        let url = code(&server.run("tree minecraft:command Bob").await);
        let data = site.get(&url);
        assert_eq!(data["metadata"]["referenceUser"]["name"], "Bob");
        assert_eq!(
            data["data"]["tree"],
            json!({ "minecraft:command.gamemode": {}, "minecraft:command.give": {} })
        );
        assert_eq!(
            data["data"]["checkResults"]["minecraft:command.give"],
            "true"
        );
        has(&server.run("tree nothing.here").await, &["tree"]);
        has(&server.run("tree . Eve").await, &["Eve"]);
        code(&server.run("tree").await);
    });
}

#[test]
fn backups_move_to_another_server() {
    run(async {
        let site = Website::open().await;
        let one = Server::start(&site.config()).await;
        for line in [
            "creategroup admin 5",
            "createtrack staff",
            "track staff append admin",
            "user Eve parent add admin",
            "user Eve permission settemp x true 1d world=y",
            "user Bob meta setprefix hello",
        ] {
            one.run(line).await;
        }
        has(&one.run("export backup").await, &["backup.json.gz"]);
        has(&one.run("export backup").await, &["already exists"]);
        for wrong in [
            "export ../x",
            "export a/b",
            "import config.yml",
            "import ../x",
        ] {
            has(&one.run(wrong).await, &["Error"]);
        }
        let two = Server::start(&site.config()).await;
        std::fs::copy(
            one.folder.join("backup.json.gz"),
            two.folder.join("b.json.gz"),
        )
        .unwrap();
        two.run("group default permission set stays").await;
        has(&two.run("import nothing").await, &["nothing"]);
        let answer = two.run("import b").await;
        has(&answer, &["COMPLETE"]);
        let eve = two.app.load_user(EVE).await.unwrap();
        assert_eq!(eve.nodes, one.app.load_user(EVE).await.unwrap().nodes);
        assert_eq!(two.app.track("staff").unwrap().groups, ["admin"]);
        assert_eq!(two.app.group("default").unwrap().nodes.len(), 1);
        assert!(two.app.current(BOB).unwrap().1.meta.prefix.is_some());

        // Over the website, and with everything else gone
        let answer = one.run("export --upload --without-users").await;
        let code = answer
            .split("import ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        two.run(&format!("import {code} --upload --replace")).await;
        assert_eq!(two.app.group("default").unwrap().nodes.len(), 0);

        // An old session of the web editor is a backup, too
        two.run("deletegroup admin").await;
        let session = site.get(&self::code(&one.run("editor").await));
        let code = site.put(session);
        two.run(&format!("import {code} --upload")).await;
        assert!(two.app.group("admin").is_some());
    });
}

#[test]
fn many_nodes_at_once() {
    run(async {
        let server = Server::start("commands-rate-limit: false").await;
        for line in [
            "group default permission set a.one true server=x",
            "group default permission set a.two",
            "user Eve permission set a.one",
            "user Bob permission set b.one",
        ] {
            server.run(line).await;
        }
        has(
            &server.run("search a.one").await,
            &["2 entries", "Eve", "default"],
        );
        has(&server.run("search ~~ %one").await, &["3 entries", "b.one"]);
        has(&server.run("search nothing").await, &["0 entries"]);

        let line = "bulkupdate all update permission c.one \"permission == a.one\"";
        let answer = server.run(line).await;
        has(
            &answer,
            &["UPDATE all SET permission='c.one' WHERE permission = 'a.one'"],
        );
        let id = answer.split("confirm ").nth(1).unwrap()[..4].to_owned();
        has(&server.run("bulkupdate confirm 99999").await, &["99999"]);
        let answer = server.run(&format!("bulkupdate confirm {id}")).await;
        has(&answer, &["successfully", "2", "1"]);
        let group = server.app.group("default").unwrap();
        let node = group
            .nodes
            .iter()
            .find(|node| node.key() == "c.one")
            .unwrap();
        assert!(node.contexts.contains("server", "x"));
        has(
            &server.run(&format!("bulkupdate confirm {id}")).await,
            &[&id],
        );

        for (line, wanted) in [
            ("bulkupdate some delete", "type"),
            ("bulkupdate all update nothing x", "Usage"),
            ("bulkupdate all delete \"permission is x\"", "is"),
            ("bulkupdate all delete permission", "permission"),
        ] {
            has(&server.run(line).await, &[wanted]);
        }
        let answer = server.run_as(Some(BOB), "bulkupdate all delete").await;
        assert!(!answer.contains("confirm"));
    });
}

#[test]
fn the_whole_server() {
    run(async {
        let server = Server::start("commands-rate-limit: false\nstorage-method: json").await;
        let answer = server.run("info").await;
        has(&answer, &["Puffkin", "JSON", "true", "1", "None"]);
        has(&server.run("networksync").await, &["not been configured"]);
        let path = server.folder.join("config.yml");
        std::fs::write(
            &path,
            "group-weight: {default: 7}\ncommands-rate-limit: false",
        )
        .unwrap();
        has(&server.run("reloadconfig").await, &["reloaded"]);
        has(&server.run("group default info").await, &["7"]);
        std::fs::write(&path, "a: [").unwrap();
        has(&server.run("reloadconfig").await, &["config.yml"]);

        // Somebody changes a file by hand
        let file = server.folder.join("json-storage/groups/default.json");
        let text = r#"{"name": "default", "permissions": ["by.hand"]}"#;
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
        server.run("sync").await;
        assert_eq!(server.check(BOB, "by.hand"), Some(true));
    });
}
