//! Types commands like an admin does, and looks at the answers.

use crate::app::Host;
use crate::storage::tests::run;
use crate::testing::{BOB, EVE, Server, fake_puffcube, until};

/// Checks that an answer has all of these parts
pub fn has(answer: &str, parts: &[&str]) {
    for part in parts {
        assert!(answer.contains(part), "{part:?} is missing in:\n{answer}");
    }
}

#[test]
fn first_steps() {
    run(async {
        let server = Server::start("").await;
        let answer = server.run_as(Some(BOB), "").await;
        has(
            &answer,
            &[
                "Running puffperms v",
                "> lp user Bob permission set luckperms.* true",
            ],
        );
        assert_eq!(server.check(BOB, "puffperms:command"), Some(false));
        assert_eq!(server.check(BOB, "minecraft:command.give"), None);

        let answer = server.run("user Bob permission set luckperms.* true").await;
        assert_eq!(
            answer,
            "[LP] Set luckperms.* to true for Bob in context global."
        );
        assert_eq!(server.check(BOB, "puffperms:command"), Some(true));
        assert_eq!(server.check(BOB, "luckperms.anything"), Some(true));
        assert_eq!(server.check(BOB, "minecraft:command.give"), None);
        until(|| server.host.refreshed.get() > 0).await;

        // Somebody who is offline
        server
            .run("user Eve permission set minecraft.command.give")
            .await;
        let answer = server.run("user eve permission info").await;
        has(&answer, &["Eve", "minecraft.command.give"]);
        let answer = server.run("user nobody info").await;
        has(&answer, &["nobody", "could not be found"]);
        has(&server.run("user bad!name info").await, &["bad!name"]);
        let answer = server.run(&format!("user {EVE} info")).await;
        has(&answer, &["Eve", EVE, "Offline", "default"]);
    });
}

#[test]
fn groups_and_parents() {
    run(async {
        let server = Server::start("commands-rate-limit: false").await;
        for line in [
            "creategroup Mod 10",
            "creategroup admin 100 Boss",
            "group admin parent add mod",
            "group mod permission set minecraft:command.gamemode",
            "group admin permission set some.* true world=the_nether",
            "group admin meta setprefix \"&c[Admin] \"",
            "group mod meta setprefix 10 \"[Mod] \"",
            "group boss meta set homes 5",
        ] {
            let answer = server.run(line).await;
            assert!(!answer.contains("Usage"), "{line}: {answer}");
        }
        assert_eq!(server.check(BOB, "minecraft:command.gamemode"), None);
        let answer = server.run("user bob parent add boss").await;
        has(
            &answer,
            &["Bob", "now inherits permissions from", "admin (Boss)"],
        );
        assert_eq!(server.check(BOB, "minecraft:command.gamemode"), Some(true));
        assert_eq!(server.check(BOB, "some.thing"), None);
        *server.host.contexts.borrow_mut() = [("world", "the_nether")].into_iter().collect();
        server.app.moved(BOB);
        assert_eq!(server.check(BOB, "some.thing"), Some(true));

        let answer = server.run("user bob info").await;
        has(
            &answer,
            &["Online", "world=the_nether", "[Admin] ", "homes", "admin"],
        );
        let answer = server.run("group admin info").await;
        has(&answer, &["Boss", "100", "mod", "[Admin] "]);
        let answer = server.run("user bob permission check some.thing").await;
        has(
            &answer,
            &[
                "inherits some.* set to true",
                "admin",
                "common.WildcardProcessor",
            ],
        );
        let answer = server.run("listgroups").await;
        let at = |name: &str| answer.find(name).unwrap();
        assert!(at("admin (Boss)") < at("mod") && at("mod") < at("default"));
        let answer = server.run("group admin listmembers").await;
        has(&answer, &["1 users", "0 groups", "Bob"]);
        let answer = server.run("group default listmembers").await;
        has(&answer, &["Eve", "Bob"]);

        // The prefix of the group counts, as its weight is higher than the priority of the other
        let answer = server.run("user bob meta info").await;
        has(&answer, &["100 - '", "10 - '", "homes = "]);
        server
            .run("group admin rename owner --update-parent-lists")
            .await;
        assert_eq!(server.check(BOB, "minecraft:command.gamemode"), Some(true));
        has(&server.run("user bob parent info").await, &["owner"]);
        server.run("deletegroup owner --update-parent-lists").await;
        assert_eq!(server.check(BOB, "minecraft:command.gamemode"), None);
        has(&server.run("user bob parent info").await, &["default"]);
        has(&server.run("deletegroup default").await, &["default"]);
        has(&server.run("group owner info").await, &["owner"]);
    });
}

#[test]
fn temporary_permissions() {
    run(async {
        let server = Server::start("temporary-add-behaviour: deny").await;
        let answer = server.run("user bob permission settemp fly 1h").await;
        has(&answer, &["fly", "true", "1 hour"]);
        let answer = server.run("user bob permission settemp fly true 1h").await;
        has(&answer, &["already has", "temporarily"]);
        let answer = server
            .run("user bob permission settemp fly true 1h accumulate")
            .await;
        has(&answer, &["2 hours"]);
        let answer = server.run("user bob permission unsettemp fly 90m").await;
        has(&answer, &["30 minutes"]);
        assert_eq!(server.check(BOB, "fly"), Some(true));
        server.run("user bob permission unsettemp fly").await;
        assert_eq!(server.check(BOB, "fly"), None);
        for wrong in ["-5", "soon"] {
            let line = format!("user bob permission settemp fly true {wrong}");
            let answer = server.run(&line).await;
            assert_eq!(server.check(BOB, "fly"), None, "{answer}");
        }

        // It ends on its own
        server.run("creategroup vip").await;
        server.run("user bob parent addtemp vip 2s").await;
        server.run("group vip meta settemp x y 2s").await;
        server
            .run("user bob permission settemp soon.gone true 2s")
            .await;
        assert_eq!(server.check(BOB, "soon.gone"), Some(true));
        until(|| server.check(BOB, "soon.gone").is_none()).await;
        let answer = server.run("user bob parent info").await;
        assert!(!answer.contains("vip"), "{answer}");
        assert!(server.app.group("vip").unwrap().nodes.is_empty());
    });
}

#[test]
fn tracks() {
    run(async {
        let server = Server::start("").await;
        for line in [
            "creategroup mod",
            "creategroup admin",
            "createtrack staff",
            "track staff append default",
            "track staff append admin",
            "track staff insert mod 2",
        ] {
            server.run(line).await;
        }
        has(
            &server.run("track staff info").await,
            &["default", "mod", "admin"],
        );
        has(
            &server.run("track staff append mod").await,
            &["already contains"],
        );
        has(&server.run("track staff insert mod x").await, &["x"]);
        let answer = server.run("user bob promote").await;
        has(&answer, &["default", "mod", "default --->"]);
        server.run("user bob promote staff").await;
        has(
            &server.run("user bob promote staff").await,
            &["end of track"],
        );
        has(
            &server.run("user bob showtracks").await,
            &["staff", "admin"],
        );
        has(&server.run("group mod showtracks").await, &["staff"]);
        has(&server.run("user bob demote staff").await, &["mod"]);
        let answer = server.run("user bob parent settrack staff 3").await;
        has(&answer, &["admin"]);
        has(
            &server.run("user bob parent cleartrack staff").await,
            &["Bob", "staff"],
        );
        has(&server.run("user bob parent info").await, &["default"]);
        server.run("track staff rename team").await;
        server.run("track team clone other").await;
        has(&server.run("listtracks").await, &["other, team"]);
        server.run("track team remove mod").await;
        server.run("track other clear").await;
        has(&server.run("track other info").await, &["None"]);
        server.run("deletetrack team").await;
        has(
            &server.run("track team info").await,
            &["team", "could not be found"],
        );
    });
}

#[test]
fn prefixes_and_meta() {
    run(async {
        let server = Server::start("").await;
        let prefix = || {
            let (_, data) = server.app.current(BOB).unwrap();
            data.meta.prefix.clone()
        };
        server.run("user bob meta addprefix 5 \"[A] \"").await;
        server
            .run("user bob meta addprefix 7 \"[B] \" server=x")
            .await;
        assert_eq!(prefix().as_deref(), Some("[A] "));
        server.run("user bob meta setprefix \"[C] \"").await;
        assert_eq!(prefix().as_deref(), Some("[C] "));
        has(
            &server.run("user bob meta addprefix high x").await,
            &["high"],
        );
        let answer = server.run("user bob meta removeprefix 1 \"[C] \"").await;
        has(&answer, &["[C] "]);
        assert_eq!(prefix(), None);
        server.run("user bob meta settempprefix 3 temp 1h").await;
        assert_eq!(prefix().as_deref(), Some("temp"));
        has(
            &server.run("user bob meta removeprefix 3 temp").await,
            &["doesn't have"],
        );
        server.run("user bob meta removetempprefix 3").await;
        assert_eq!(prefix(), None);
        server.run("user bob meta set homes 3").await;
        server.run("user bob meta set homes 4").await;
        let (_, data) = server.app.current(BOB).unwrap();
        assert_eq!(data.meta.selected["homes"], "4");
        has(
            &server.run("user bob meta set homes 4").await,
            &["already has"],
        );
        has(
            &server.run("user bob meta unset HOMES").await,
            &["Unset", "HOMES"],
        );
        has(
            &server.run("user bob meta unset homes").await,
            &["doesn't have"],
        );
        let answer = server.run("user bob meta clear prefix server=x").await;
        has(&answer, &["prefix", "1 node was removed"]);
        has(&server.run("user bob clear").await, &["Bob"]);
        has(&server.run("user bob meta info").await, &["no prefixes"]);
    });
}

#[test]
fn help_and_mistakes() {
    run(async {
        let server = Server::start("").await;
        let answer = server.run("help").await;
        has(&answer, &["> /lp user <user>", "> /lp editor [type]"]);
        assert!(!answer.contains("applyedits"));
        has(
            &server.run("user").await,
            &[
                "User Sub Commands",
                "/lp user <user>",
                "> promote - [track]",
            ],
        );
        has(
            &server.run("user bob permission").await,
            &["/lp user <user> permission", "> set - <node> [true|false]"],
        );
        has(
            &server.run("user bob permission set").await,
            &["Command Usage", "the permission node to set"],
        );
        has(
            &server.run("group default nonsense").await,
            &["not recognised"],
        );
        has(&server.run("creategroup \"a b\"").await, &["a b"]);
        // Answers are in the language of the console here, but quotes work everywhere
        has(
            &server.run("user bob permission set \"with space\"").await,
            &["with space"],
        );
    });
}

#[test]
fn who_may_do_what() {
    run(async {
        let server = Server::start("commands-rate-limit: false").await;
        let bob = Some(BOB);
        has(
            &server.run_as(bob, "creategroup x").await,
            &["Running puffperms"],
        );
        assert!(server.app.group("x").is_none());
        server
            .run("user bob permission set luckperms.user.info")
            .await;
        has(&server.run_as(bob, "user eve info").await, &["Eve"]);
        let answer = server
            .run_as(bob, "user bob permission set luckperms.*")
            .await;
        has(&answer, &["do not have permission"]);
        assert_eq!(server.complete(bob, ""), ["user"]);
        assert_eq!(server.complete(bob, "user bob "), ["info"]);

        // Operators may do everything
        server.host.set_op(BOB, true);
        server.run_as(bob, "creategroup x").await;
        assert!(server.app.group("x").is_some());
    });
    run(async {
        let config = "commands-read-only-mode:\n  players: true\ncommands-rate-limit: true";
        let server = Server::start(config).await;
        server.host.set_op(BOB, true);
        let answer = server.run_as(Some(BOB), "creategroup x").await;
        assert!(server.app.group("x").is_none(), "{answer}");
        // Too fast
        assert_eq!(server.run_as(Some(BOB), "listgroups").await, "");
        tokio::time::sleep(std::time::Duration::from_millis(550)).await;
        has(&server.run_as(Some(BOB), "listgroups").await, &["default"]);
    });
}

#[test]
fn exact_permissions() {
    run(async {
        let config = "argument-based-command-permissions: true\n\
                      require-sender-group-membership-to-modify: true\n\
                      commands-rate-limit: false";
        let server = Server::start(config).await;
        let bob = Some(BOB);
        for line in [
            "creategroup mod",
            "creategroup admin",
            "user bob permission set luckperms.user.parent.add",
            "user bob parent add mod",
        ] {
            server.run(line).await;
        }
        let denied = &["do not have permission"];
        let line = "user eve parent add mod";
        has(&server.run_as(bob, line).await, denied);
        server
            .run("user bob permission set luckperms.modify.user.others")
            .await;
        has(&server.run_as(bob, line).await, denied);
        server
            .run("user bob permission set luckperms.usecontext.global")
            .await;
        has(&server.run_as(bob, line).await, denied);
        server
            .run("user bob permission set luckperms.user.parent.add.mod")
            .await;
        has(&server.run_as(bob, line).await, &["Eve", "now inherits"]);
        // Bob is not in this group
        server
            .run("user bob permission set luckperms.user.parent.add.admin")
            .await;
        has(
            &server.run_as(bob, "user eve parent add admin").await,
            denied,
        );
        has(&server.run_as(bob, "user bob parent add mod").await, denied);
    });
}

#[test]
fn the_log_remembers() {
    run(async {
        let server = Server::start("commands-rate-limit: false").await;
        server.run("log recent").await;
        for n in 0..12 {
            server.run(&format!("creategroup g{n}")).await;
        }
        server.host.set_op(BOB, true);
        let answer = server
            .run_as(Some(BOB), "user eve permission set a.b")
            .await;
        assert!(!answer.contains("LOG"), "{answer}");
        // Bob is told what others do
        server.run("user eve permission set c.d").await;
        has(
            &server.said(BOB),
            &["LOG", "Eve", "permission set c.d true"],
        );
        server.app.stop().await;
        let answer = server.run("log recent").await;
        has(&answer, &["page", "1", "2", "permission set c.d true"]);
        has(&server.run("log recent 2").await, &["create"]);
        has(&server.run("log recent 9").await, &["2"]);
        let answer = server.run("log recent bob").await;
        has(&answer, &["a.b"]);
        assert!(!answer.contains("c.d"));
        has(&server.run("log userhistory eve").await, &["a.b", "c.d"]);
        let answer = server.run("log grouphistory g3").await;
        assert!(answer.contains("g3") && !answer.contains("g4"));
        has(&server.run("log search c.d 1").await, &["c.d"]);
        has(&server.run("log search nothing").await, &["No log entries"]);

        server.run_as(Some(BOB), "log notify off").await;
        assert!(server.app.ignores_log(BOB));
        server.run("user eve permission set e.f").await;
        assert_eq!(server.said(BOB), "");
        server.run_as(Some(BOB), "log notify").await;
        assert!(!server.app.ignores_log(BOB));
        has(&server.run("log notify").await, &["console"]);
    });
}

#[test]
fn completion() {
    run(async {
        let server = Server::start("").await;
        server.run("creategroup mod").await;
        server.run("createtrack staff").await;
        let complete = |input: &str| server.complete(None, input);
        assert_eq!(complete("cre"), ["creategroup", "createtrack"]);
        assert_eq!(complete("user b"), ["Bob"]);
        assert_eq!(complete("group "), ["default", "mod"]);
        assert_eq!(complete("u Bob pe"), ["permission"]);
        assert_eq!(complete("u Bob p uns"), ["unset", "unsettemp"]);
        assert_eq!(complete("u Bob p set minecraft:"), ["minecraft:command"]);
        assert_eq!(
            complete("u Bob p set minecraft:command.g"),
            ["minecraft:command.gamemode", "minecraft:command.give"]
        );
        assert_eq!(complete("u Bob p set x "), ["true", "false"]);
        assert_eq!(complete("u Bob p set x true w"), ["world="]);
        assert_eq!(
            complete("u Bob p set x true a=b world=the"),
            ["world=the_nether"]
        );
        assert_eq!(complete("u Bob g settrack s"), ["staff"]);
        assert!(complete("u Bob meta set x \"open ").is_empty());
        let sender = server.sender(None);
        assert_eq!(super::complete(&server.app, &sender, "user b").0, 5);
    });
}

#[test]
fn servers_of_a_network_share() {
    run(async {
        let puffcube = fake_puffcube().await;
        // So that no real database of this computer gets in the way
        let choice = |_| Some(serde_json::json!("puffcube"));
        puffcube
            .change("puffperms", "storage", choice)
            .await
            .unwrap();
        let one = Server::start_at("", puffcube.clone()).await;
        let two = Server::start_at("", puffcube).await;
        assert_eq!(one.app.storage.name(), "Puffcube");
        assert!(one.app.static_contexts().contains("server", "bedwars"));
        // Both have to be listening
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        one.run("creategroup mod").await;
        one.run("group mod permission set some.thing true server=bedwars")
            .await;
        one.run("user bob parent add mod").await;
        until(|| two.check(BOB, "some.thing") == Some(true)).await;
        two.run("group mod permission set other.thing").await;
        until(|| one.check(BOB, "other.thing") == Some(true)).await;
        assert_eq!(one.check(BOB, "some.thing"), Some(true));
        two.run("user bob permission set only.bob false").await;
        until(|| one.check(BOB, "only.bob") == Some(false)).await;
        one.app.stop().await;
        two.app.stop().await;
        has(&one.run("log recent").await, &["Console@bedwars-1"]);
    });
}
