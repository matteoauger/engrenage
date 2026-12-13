# Player-management decisions

Decisions captured while preparing issue [#42: Player management](https://github.com/matteoauger/engrenage/issues/42), part of milestone 8. This document records the agreed product scope, interaction model, and deliverable breakdown. Game-command details still need verification against the running Vintage Story server.

## Agreed UI and scope

- The Players page lists all known players from `playerdata.json`, including offline players. Merge whitelist and ban records so their status is visible even if a record is absent from the player roster.
- The main table has dedicated columns for **Name**, **Online status**, **Role**, **Whitelist status**, and **Ban status**.
- A row overflow menu shows **Last joined**, **Player ID** (`PlayerUID`), and player actions. Place role change, kick, ban, and unban actions in this menu.
- A dedicated Whitelist page shows entries, allows enabling/disabling the whitelist, and supports autocomplete plus manual name entry when the player is not already known.
- Include a banned-player view and unban action as part of moderation management.
- Kick and ban allow an optional reason. Kick, ban, and role changes require a confirmation dialog; enter the reason in that flow where applicable.
- Timed ban choices default to 1 hour, 1 day, 7 days, and 30 days, plus permanent. The Config page will let the admin edit the timed presets.
- Player-group management and milestone server/performance stats are outside issue #42.

## State and command execution

- Read `Playerdata/playerdata.json`, `playerswhitelisted.json`, and `playersbanned.json` as read-only sources for the player roster and displayed metadata. The running game owns these files; Engrenage must not write them directly.
- Use the running Vintage Story server's console command interface for all mutations. Build allowlisted, typed commands in the backend; do not expose arbitrary command text through the API.
- Use `PlayerUID` as the stable identity and resolve the latest known name before building a command. Keep manual name entry for players absent from the local roster.
- Missing files represent empty collections. Read failures or malformed JSON return a stable `503 player_data_unavailable` response; they never fail server startup or masquerade as an empty roster.
- A successful stdin write confirms only that Engrenage sent a command, not that the game accepted it. Verify command output and refresh read-only snapshots before presenting an action as complete.
- Verify exact syntax and response formats against the running server's `/help` before implementation. The linked wiki command list is outdated.

## Online presence and console visibility

- Track online status from join, leave, and removal events in the server's captured output. The parser runs in the bridge's existing console-tail task, seeds from the session capture, and updates in-memory presence without depending on a WebSocket client.
- Maintain an in-memory online set from parsed events and seed it by replaying the current session's captured output. Do not periodically poll `/list clients`; this avoids command noise and recurring work.
- If the event stream is reset or cannot be interpreted reliably, show status as unknown rather than incorrectly marking players offline.
- The Players page will refetch `GET /api/players` every 3 seconds while open. This reads Engrenage's snapshot and does not issue game-server commands.
- Commands sent through stdin and their server responses remain visible in the dashboard console. There is no documented built-in silent stdin route; do not filter manager-generated command output for this feature.
- Console output is admin/log output, not player chat by default. Some game actions may separately notify the affected player.
- Serialize command writes and keep them one command per line. The first implementation spaces managed commands by 150 ms; verify behavior for the deployed version. An upstream issue reports rapid consecutive stdin commands being combined.

## Command behavior

- Whitelist: add/remove entries and enable/disable enforcement using verified server commands.
- Role: use a dedicated dialog to assign one of the supported roles with `/player <player> role <role>`. The choices are `uvisitor`, `crvisitor`, `limitedsuplayer`, `limitedcrplayer`, `suplayer` (default), `crplayer`, `sumod`, `crmod`, and `admin`. This is a direct, lasting assignment; do not save or restore a previous role.
- Kick: `/kick <player> [reason]`, subject to live-server syntax verification.
- Ban: expose the configured timed presets and permanent choice; pass the optional reason where supported. Current 1.22-era references distinguish `/ban` from `/hardban`.
- Unban: use the verified server unban command.

## Deliverable modules

Each module should include its relevant backend/frontend work and focused verification, and remain independently reviewable.

1. **Player-data roster and command foundation** — Parse player/whitelist/ban snapshots read-only; add typed command construction, serialized command dispatch, refresh/error handling, and relevant tests.
2. **Live online-presence tracking** — Parse join/leave/removal events from the captured output, replay session output to seed the set, map names to player UIDs, and test chunking/session reset behavior.
3. **Whitelist management** — Build the dedicated page, entry list, mode toggle, autocomplete/manual addition, removal, command handling, and tests.
4. **Moderation and bans** — Add kick, timed/permanent ban, banned-player display, unban, confirmation/reason flows, and tests.
5. **Player role management** — Add a localized role selector, direct typed role assignment, command verification, and tests for the supported roles.
6. **Ban-preset settings and integration** — Add editable presets to the Config page and configuration API/store; finish navigation, translations, responsive behavior, audit coverage, and end-to-end checks.

## Implementation checks

1. Verify join, leave, and removal event formats in `manager-console.out` on Vintage Story 1.22.7, including player names with spaces and split output chunks.
2. Confirm whitelist, kick, timed/permanent ban, unban, and role-change syntax and response text with live `/help`.
3. Keep the supported role choices aligned with the running server's `/help` output.
4. Define validation for configured ban presets (positive duration, supported unit, unique display label) and behavior if the configured list is empty.

## References

- [Issue #42](https://github.com/matteoauger/engrenage/issues/42)
- [Vintage Story server commands](https://wiki.vintagestory.at/List_of_server_commands) — marked outdated; use live `/help` output for exact syntax.
- [Vintage Story `ICoreServerAPI` docs](https://apidocs.vintagestory.at/api/Vintagestory.API.Server.ICoreServerAPI.html) — `InjectConsole` runs through the server console input processing system and is a mod API.
- [Vintage Story upstream issue #4458](https://github.com/anegostudios/VintageStory-Issues/issues/4458) — report of rapid stdin command writes being combined (reported on 1.19.8).
- [Vintage RCON mod](https://mods.vintagestory.at/vintagercon) — third-party option with a separate request/response transport; not selected because it injects into the console, adds a mod dependency, and its listed release does not specifically verify Vintage Story 1.22.7.
