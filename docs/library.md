Bob can use `/gamemode`, and Eve can't. puffperms decides who may do what on your server: with groups, ranks and prefixes, and with the web editor that you may know from LuckPerms.

## Start in one minute

1. Type `/lp creategroup admin` to make a group.
2. Type `/lp user Bob parent add admin` to put Bob into it. Take your own name.
3. Type `/lp editor` and open the link. Click on the group and add what it may do.

You have to be an operator for this. Changes count right away, and nobody has to join again.

## Commands

| Command | What it does |
| --- | --- |
| `/lp editor` | Opens the web editor |
| `/lp creategroup vip` | Makes a group. `/lp deletegroup vip` removes it |
| `/lp group vip permission set minecraft:command.time true` | Everybody in the group can use `/time` |
| `/lp group vip meta setprefix 10 "<gold>[VIP] "` | Gives them a prefix. To see it in chat, turn on `chat-formatter` in the settings |
| `/lp user Bob parent add vip` | Puts somebody into a group |
| `/lp user Bob parent addtemp vip 7d` | Only for seven days |
| `/lp user Bob permission set minecraft:command.kick false` | Forbids something |
| `/lp createtrack staff` | Makes a ladder of groups |
| `/lp track staff append vip` | Puts a group on the ladder |
| `/lp user Bob promote staff` | One step up. `demote` goes down |
| `/lp user Bob info` | Shows what somebody has |
| `/lp verbose on` | Shows which permission a command needs |
| `/lp search minecraft:command.time` | Shows who has a permission |
| `/lp log recent` | Shows who changed what |
| `/lp export backup` | Saves everything in one file. `/lp import backup` reads it |

There are more. Type `/lp` to see all of them. They are the same as in LuckPerms.

## Who can use it

Operators can use everything. Somebody else needs a permission, such as `luckperms.editor` for `/lp editor` or `luckperms.*` for all of it.

## Several servers

In a network on Puffcube, all servers share their groups and ranks by themselves. Add `server=bedwars` at the end of a command, and it only counts in that group of servers.

## Settings

You don't have to change any. They are in `plugins/data/puffperms/config.yml`, and each one has a sentence that explains it. After a change, type `/lp reloadconfig`.

| Setting | Without a change |
| --- | --- |
| `chat-formatter` | Off. Turn it on to see prefixes in chat, if no other plugin does that |
| `storage-method` | Shared in a network on Puffcube, otherwise files on your server |
| `auto-op`, `enable-ops` | Operators work as always |
| `auto-install-translations` | Players see the language that they chose in Minecraft |

## Placeholders

Write them into any text of the server, such as the tab list, a scoreboard or a sign. Each player sees their own values.

| Placeholder | What it shows |
| --- | --- |
| `%puffperms_prefix%`, `%puffperms_suffix%` | With its colours |
| `%puffperms_primary_group_name%` | The most important group |
| `%puffperms_groups%` | All groups that the player was put into |
| `%puffperms_meta_max-homes%` | The value of `max-homes`, or of any other key |
| `%puffperms_in_group_vip%` | `yes` or `no` |
| `%puffperms_check_permission_shop.use%` | `yes` or `no` |

## What goes to the web

The editor is on luckperms.net. When you type `/lp editor`, `/lp tree` or `/lp verbose upload`, names, UUIDs and permissions of players go there, and whoever has the link can see them. If you don't use these commands, nothing about players leaves your server. Everything else also works without the web.

## Good to know

- It needs Puffkin 0.4.4 or newer.
- For other plugins: they can ask puffperms for prefixes, groups and values. The page of the source code says how.
- puffperms is a port of LuckPerms, but not made or supported by its team. Please report problems [to us](https://github.com/ModLabsCC/puffperms/issues) and not to them.
