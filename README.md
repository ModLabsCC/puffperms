# puffperms

Decide who may do what on your [Puffkin](https://puffcube.net/puffkin) server: groups, permissions, prefixes and ranks, with the web editor of LuckPerms.

puffperms is a port of [LuckPerms](https://github.com/LuckPerms/LuckPerms) to Rust. It is a native WebAssembly plugin and needs no Java. The commands and permissions have the same names, so most of the [LuckPerms wiki](https://luckperms.net/wiki) helps here too.

puffperms is not made or supported by the LuckPerms team. Please [report problems here](https://github.com/ModLabsCC/puffperms/issues) and not to them.

## Install

You need Puffkin 0.4.4 or newer.

1. Put `puffperms.wasm` into the folder `plugins` of your server. [How to build it](#build-it)
2. Start the server. The console says `Version … is ready`.
3. The settings are now in `plugins/data/puffperms/config.yml`. You don't have to change any of them.

## First steps

Type these in the console, or in the game as an operator. In the console, leave out the `/`.

```text
/lp creategroup admin
/lp group admin permission set minecraft:command.gamemode true
/lp group admin meta setprefix 100 "<red>[Admin] "
/lp user Bob parent add admin
/lp editor
```

Bob can use `/gamemode` right away, without joining again. The last command gives you a link to the web editor.

Everybody is in the group `default`. What you set there counts for all players.

## Commands

All of them also work with `/luckperms`, `/puffperms`, `/perm`, `/perms` and `/permissions`. Type one without anything behind it to see what it takes.

| Command | What it does |
| --- | --- |
| `/lp user Bob info` | Shows groups, prefix and contexts of a player |
| `/lp user Bob permission set shop.use true` | Gives a permission. `false` forbids it |
| `/lp user Bob permission settemp fly.use true 1d` | The same for one day |
| `/lp user Bob permission check shop.use` | Says whether somebody has it, and from where |
| `/lp user Bob parent add vip` | Puts a player into a group |
| `/lp user Bob promote staff` | One step up on a track. `demote` goes down |
| `/lp user Bob clone Eve` | Eve gets everything that Bob has |
| `/lp group vip permission set shop.use true` | Everything above works with groups too |
| `/lp group vip parent add default` | A group gets everything from another one |
| `/lp group vip setweight 10` | Groups with a higher weight win |
| `/lp group vip setdisplayname VIP` | Shows another name for a group |
| `/lp group vip listmembers` | Who is in there |
| `/lp group vip rename gold` | Also `clone` |
| `/lp group vip meta setprefix 10 "<gold>[VIP] "` | Also `setsuffix`, `addprefix`, `settempprefix`, `removeprefix` … |
| `/lp group vip meta set max-homes 5` | Any value for other plugins |
| `/lp creategroup vip`, `/lp deletegroup vip`, `/lp listgroups` | Groups |
| `/lp createtrack staff`, `/lp deletetrack staff`, `/lp listtracks` | Tracks, which are ladders of groups |
| `/lp track staff append vip` | Also `insert`, `remove`, `clear`, `rename`, `clone`, `info` and `editor` |
| `/lp editor` | Opens the web editor. Also `/lp group vip editor` |
| `/lp verbose on` | Shows every question for a permission. `record` and `upload` put them on a website |
| `/lp verbose command Bob help` | Lets somebody type a command and shows what it asks |
| `/lp tree minecraft Bob` | Shows all permissions as a tree on a website |
| `/lp search shop.use` | Who has this permission |
| `/lp log recent` | Who changed what. Also `search`, `notify`, `userhistory`, `grouphistory` and `trackhistory` |
| `/lp export backup`, `/lp import backup` | Everything in one file, `backup.json.gz` |
| `/lp bulkupdate all update server lobby "server == hub"` | Changes many entries at once. Only in the console |
| `/lp sync`, `/lp networksync` | Reads everything again, here or on all servers |
| `/lp reloadconfig` | Reads the settings again |
| `/lp translations install` | Gets the newest translations |
| `/lp info` | Storage, messages and version |

`/lp` does not work from command blocks.

## Who may use `/lp`

The console may do everything, and so may operators unless you set `commands-allow-op: false`. Everybody else needs a permission. They are the same as in LuckPerms:

- `luckperms.*` allows everything.
- `luckperms.editor` allows `/lp editor`, `luckperms.user.info` allows `/lp user NAME info`, `luckperms.group.permission.set` allows `/lp group NAME permission set`, and so on.
- `luckperms.log.notify` shows in chat what others change.

## Only in some places

A permission can count for one server, world or game mode only. Add that at the end:

```text
/lp group builder permission set minecraft:command.gamemode true world=creative
/lp group vip permission set shop.use true server=bedwars
```

| Word | Value |
| --- | --- |
| `server` | The name of the server. See `server` in the settings |
| `world` | `overworld`, `the_nether`, `the_end`, or the name of another world |
| `dimension-type` | `overworld`, `the_nether` or `the_end`, also in other worlds |
| `gamemode` | `survival`, `creative`, `adventure` or `spectator` |

You can add more of your own in `contexts.json`.

## Several servers

**On Puffcube, there is nothing to set up.** All servers of a network share their permissions, and changes count everywhere right away. The group of a server is its name: `server=bedwars` counts on `bedwars-1`, `bedwars-2` and all others of that group. If the network has a PostgreSQL when puffperms starts there for the first time, everything goes in there, otherwise into the data of the network. It stays there, also if you add a database later. To move, use `/lp export`, change `storage-method`, and use `/lp import`.

**Anywhere else,** let all servers use the same database:

```yaml
storage-method: postgresql   # or mysql, mariadb, mongodb
data:
  address: 192.0.2.10
  database: minecraft
  username: puffperms
  password: 'secret'
```

Without a database, everything is in files in `plugins/data/puffperms/yaml-storage`. You can change them by hand while the server runs.

Servers tell each other about changes through the network on Puffcube, the database, Redis or NATS. If a server cannot reach its storage, it says so in the log, tries again every ten seconds, and lets nobody in until it works.

## Prefixes in chat

LuckPerms leaves this to other plugins. If you have none for it, turn it on in `config.yml` and type `/lp reloadconfig`:

```yaml
chat-formatter:
  enabled: true
```

Prefixes can be written with colours such as `<red>` and `<gradient:red:blue>`, or in the old way with `&c`.

## Placeholders

Use them in any text of the server, such as the header of the tab list, a scoreboard, a sign or an item. Each player sees their own values there, and they change by themselves. So a name tag with `%puffperms_prefix%` shows everybody their own prefix, and not the one of that player.

This shows everybody their group at the top of the screen:

```text
/bossbar add minecraft:rank "Your rank: %puffperms_primary_group_name%"
/bossbar set minecraft:rank players @a
```

| Placeholder | What it shows |
| --- | --- |
| `%puffperms_prefix%`, `%puffperms_suffix%` | With its colours |
| `%puffperms_primary_group_name%` | The most important group |
| `%puffperms_groups%` | The groups that the player was put into |
| `%puffperms_inherited_groups%` | Also those that these groups get everything from |
| `%puffperms_meta_max-homes%` | The value of `max-homes`, or of any other key |
| `%puffperms_in_group_vip%` | `yes` or `no` |
| `%puffperms_inherits_group_vip%` | The same, also through other groups |
| `%puffperms_check_permission_shop.use%` | `yes` or `no` |

They have the names and answers of those from LuckPerms, but with `puffperms` in front. `/placeholder parse Bob %puffperms_prefix%` shows what Bob would see.

## The website

`/lp editor`, `/lp verbose upload`, `/lp tree` and exports with `--upload` use the website luckperms.net. **Names, UUIDs and permissions of players go there**, also of some players who are not online. Whoever has the link can see them. If you don't use these commands, nothing about players goes there.

The first time you open the editor in a browser, it shows you a command such as `/lp trusteditor 1a2b-3c4d`. After that, changes count as soon as you press **Apply**. If you don't trust it, the editor gives you a command that saves.

Once a day, puffperms gets its translations from there. Set `auto-install-translations: false` if you don't want that. Players see the language that they chose in Minecraft.

On Puffcube, servers have no internet, and Puffcube passes on only what is needed here.

## What it asks Puffkin for

| Permission | Why |
| --- | --- |
| `fs.write.data` | Saves settings, groups and players in its own folder |
| `http.outbound` | The network on Puffcube, and the website of LuckPerms |
| `network.tcp.connect` | PostgreSQL, MySQL, MariaDB, MongoDB, Redis and NATS |
| `network.dns` | Finds a database by its name |

## For other plugins

**Ask for a permission** the way Puffkin offers it, with `player.has_permission("shop.use")`. puffperms answers.

**Ask for a prefix, groups or other values** with a message. It is JSON in both directions, and the player can be a name or a UUID, also of somebody who is not online:

```rust
use puffkin_plugin_api::ipc;

let question = br#"{"player": "Bob"}"#.to_vec();
match ipc::send_ipc_message("puffperms".into(), question).await {
    Ok(Ok(answer)) => {} // The bytes of the JSON
    Ok(Err(why)) => {}   // Such as "nobody knows Bob"
    Err(_) => {}         // puffperms is not on this server
}
```

Put `puffperms` into the `dependencies` of your plugin, so that it is there first.

| Question | Answer |
| --- | --- |
| `{"player": "Bob"}` | `{"uuid": "…", "name": "Bob", "prefix": "<red>[Admin] ", "suffix": null, "primary_group": "admin", "groups": ["default", "admin"], "weight": 100, "meta": {"max-homes": "5"}}` |
| `{"player": "Bob", "permission": "shop.use"}` | `{"value": true}`, `false`, or `null` if nobody set it |
| `{"player": "Bob", "meta": "max-homes"}` | `{"value": "5"}`, or `null` |

`weight` is the highest one of all these groups, for example to sort players by rank. It is `null` if none of them has one.

**Change something** by running a command as the console, such as `lp user Bob parent add vip`.

## Coming from LuckPerms

Type `/lp export backup` on the old server, put `backup.json.gz` into `plugins/data/puffperms`, and type `/lp import backup`. The names of permissions of Puffkin are different from those of Bukkit, though: `/gamemode` needs `minecraft:command.gamemode`, with a colon. `/lp verbose on` shows what a command asks for.

These parts of LuckPerms are not here:

- H2 and SQLite as storage, RabbitMQ as messages, and the REST API
- TLS for connections to databases, and addresses with `mongodb+srv://`
- The Java API and Vault. See [For other plugins](#for-other-plugins)

## Build it

You need [Rust](https://rustup.rs) 1.100 or newer.

```sh
rustup target add wasm32-wasip3
cargo build --release --target wasm32-wasip3
```

The plugin is then in `target/wasm32-wasip3/release/puffperms.wasm`.

`cargo test` runs the tests, without a Minecraft server. Those for databases only run if you say where one is, as in [the checks on GitHub](.github/workflows/checks.yml).

| Folder | What is in it |
| --- | --- |
| `src/lib.rs` | What Puffkin has to know about the plugin |
| `src/server.rs` | Events and commands of the server |
| `src/app.rs` | Groups, tracks and players while the server runs |
| `src/placeholders.rs`, `src/api.rs` | What texts and other plugins can ask for |
| `src/core` | Works out who has which permission |
| `src/commands`, `src/messages`, `src/lang` | Everything after `/lp`, and what it says |
| `src/storage`, `src/messaging` | Files, databases and messages between servers |
| `src/web` | The website of LuckPerms |

## Licence

[MIT](LICENSE), like LuckPerms. The English texts in `src/lang` come from LuckPerms.
