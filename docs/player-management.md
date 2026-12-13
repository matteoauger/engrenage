# Vintage Story player-management data

Findings from the local Vintage Story server data directory and current
server-command references. The local server data directory is
`data/server_data/`; the player files are in the case-sensitive path
`Playerdata/` (lowercase `d`). The local server config identifies Vintage
Story 1.22.7.

This document records file shapes and integration notes, not the current
server's player records. Player names, UIDs, ban reasons, issuer names, and
server identifiers are intentionally excluded.

## Player-data files

### `Playerdata/playerdata.json`

Top-level JSON array of player records. It contains players known to the
server, including players who are currently offline. Fields useful to the
dashboard include:

| Field | Observed shape | Use |
| --- | --- | --- |
| `PlayerUID` | string | Stable identity; use to join records across files. |
| `LastKnownPlayername` | string | Display name and command target for known players. |
| `RoleCode` | string | Current role; `admin` indicates admin/OP. |
| `PermaPrivileges` | array of strings | Explicitly granted privileges. |
| `DeniedPrivileges` | array of strings | Explicitly revoked privileges. |
| `PlayerGroupMemberShips` | object | Group memberships. Preserve this exact spelling/casing when deserializing. |
| `FirstJoinDate`, `LastJoinDate`, `LastCharacterSelectionDate` | strings or null | Display-only timestamps. The observed formatting is locale-dependent; do not assume ISO 8601. |
| `ExtraLandClaimAllowance`, `ExtraLandClaimAreas` | integers | Additional player-specific allowances. |

Other observed fields include `AllowInvite` (boolean) and `CustomPlayerData`
(object). These can be ignored by the initial player-management UI but should
not be required for a valid record.

Use this file as the read-only roster source, including for offline players.
Merge by `PlayerUID` with whitelist and ban records so entries absent from the
roster can still be displayed. Never write these files directly; the running
game owns them.

The file does not provide a current online flag. Online status is planned to
come from join/leave/removal events in the server's captured output rather than
repeated `/list clients` polling.

### `Playerdata/playerswhitelisted.json`

Top-level array of whitelist records. The observed record fields are
`PlayerUID`, `PlayerName`, `UntilDate`, `Reason`, and `IssuedByPlayerName`.
`UntilDate` is an ISO-8601 timestamp with an offset; `Reason` may be null.
Join whitelist records to player records by `PlayerUID`, since the display
name can differ from `LastKnownPlayername`. `whitelistStatus: listed` means an
entry exists in the source file; the preserved `UntilDate` must be considered
when presenting whether that entry is still valid.

### `Playerdata/playersbanned.json`

Top-level array of ban records with the same observed field names as whitelist
records: `PlayerUID`, `PlayerName`, `UntilDate`, `Reason`, and
`IssuedByPlayerName`. `UntilDate` distinguishes expiry; the UI should retain
the reason and issuer when showing active bans. `banStatus: listed` means an
entry exists in the source file; it does not by itself establish that the ban
has not expired.

### `Playerdata/playergroups.json`

The local file was an empty array, so it did not provide an example group
record to document. Do not infer the group-record schema from the empty file.
Player group management is outside issue #42's requirements.

## Server configuration

`serverconfig.json` contains a `Roles` array. Each role has a `Code`, display
name, privilege level, privileges, and other role settings. The configured
default role is `DefaultRoleCode` (observed as `suplayer`). Read role
definitions from this file if the UI needs to display role names or preserve a
player's role while changing admin status.

The player whitelist mode is the numeric `WhitelistMode` setting:

| Value | Meaning |
| --- | --- |
| `0` | Default behavior (on for a dedicated server; off for a singleplayer world opened to LAN) |
| `1` | Whitelist off |
| `2` | Whitelist on |

`ModIdBlackList` and `ModIdWhiteList` in this file concern mods, not player
access. Player bans are represented separately in `playersbanned.json`.

## Command and integration notes

- Read the JSON files as the source for roster and list displays, but use
  server commands for mutations. The running game owns these files and may
  rewrite them; never edit them directly.
- Current references document `/whitelist add <player>`,
  `/whitelist remove <player>`, `/whitelist on`, and `/whitelist off`.
- `/serverconfig whitelistmode` reports the current enforcement mode; changing
  it with `/whitelist on|off` updates `WhitelistMode` in `serverconfig.json`.
  Engrenage reads that game-managed value for display and never edits the file.
- `/op <player>` grants the `admin` role. There is no documented `/deop`;
  removing OP is a role change via `/player <player> role <role>`. Avoid
  silently replacing an existing non-admin role with `suplayer`.
- `/kick <player> [reason]` supports an optional reason in current references.
- Current 1.22-era references distinguish timed `/ban` from permanent
  `/hardban`; `/unban <player>` removes a ban. Verify exact syntax using the
  running server's `/help` because command details vary and the linked wiki
  command list is marked outdated (last verified for 1.15).
- The local server logs contain join, leave, and removal events in forms such
  as `[Event] <name> <endpoint> joins.`, `[Event] Player <name> left.`, and
  `[Event] Player <name> got removed. Reason: ...`. Verify these appear in
  Engrenage's captured `manager-console.out` on Vintage Story 1.22.7 before
  using them as the online-presence source.
- Engrenage's console bridge captures output as text. Parse complete event
  lines from the stream, preserve partial lines between chunks, and reset or
  rebuild in-memory presence when a session's capture is recreated. If event
  tracking cannot be trusted, expose an unknown status rather than silently
  treating the player as offline.
- Player names are not stable identifiers. Use `PlayerUID` to merge the
  roster, whitelist, and ban records; send the latest known name to commands.
  A manually entered name must remain possible for a player who has never
  joined and therefore is absent from `playerdata.json`.
- Reads should tolerate a missing file and report malformed/transient JSON
  safely. Do not make a corrupt or briefly rewritten player-data file fatal to
  server startup.

## References

- [Vintage Story server commands](https://wiki.vintagestory.at/List_of_server_commands) — marked outdated; use the live server's `/help` for exact syntax.
- [Dedicated server guide](https://wiki.vintagestory.at/Guide:Dedicated_Server/en) — data directory and whitelist guidance.
- [IPlayerDataManager API](https://apidocs.vintagestory.at/api/Vintagestory.API.Server.IPlayerDataManager.html) — documents `PlayerDataByUid` as the contents of `Playerdata/playerdata.json`.
- [IServerPlayerData API](https://apidocs.vintagestory.at/api/Vintagestory.API.Server.IServerPlayerData.html) — player UID, last known name, role, privileges, join dates, and group membership properties.
