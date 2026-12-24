# External references

External documentation relevant to this project.

## VintageStory
- [VintageStory server hosting](https://wiki.vintagestory.at/Guide:Dedicated_Server#Dedicated_server_on_Linux)
- [VintageStory Server commands list](https://wiki.vintagestory.at/List_of_server_commands)
- [VintageStory server configuration](https://wiki.vintagestory.at/Server_Config)
- [VintageStory world configuration](https://wiki.vintagestory.at/World_Configuration)

### Dashboard metrics validation

Read-only command replies were checked against a live Vintage Story **1.22.7**
dedicated server on 2026-12-18. The console capture includes the command
handling line followed by the reply. The dashboard no longer polls `/stats`;
performance and network metrics are deferred until a mod can expose them
without repeated console commands.

- `/time` replies with `Server time: 1. May, Year 0, 11:49`; this is displayed
  as reported and is not extrapolated as wall-clock time.
- `/nexttempstorm` replies with `The next temporal storm is in 13.3 days`;
  the value is game days. While an event is active, output can instead read
  `Heavy Storm still active for 0.2 days`.
- `/worldconfig gameMode` replies with
  `gameMode currently has value: survival`.
- `/stats` included tick time, ticks/s, loaded data and TCP/UDP throughput
  (for example `Network TCP: 12.5 Packets/s or 32.7 Kb/s`). This historical
  observation is not used by the dashboard.
- `/weather` with no arguments threw a `NullReferenceException` from
  `WeatherSystemCommands.GetWeatherInfo` on this headless server. Do not query
  this command from the dashboard or present weather as a spawn-region value
  unless a future supported vanilla interface is verified.

### Version feed + server tarballs (used by the `downloader` crate)

- **Version feed (public, unauthenticated):**
  `https://mods.vintagestory.at/api/gameversions` — JSON list of every
  released game version, including pre-releases:
  `{"statuscode":"200","gameversions":[{"tagid":…,"name":"1.22.0-rc.10",…}]}`
- **Server tarballs are only hosted server-only** under a deterministic
  per-channel layout on `cdn.vintagestory.at` (verified via HEAD request):
  - stable (`1.22.7`): `gamefiles/stable/vs_server_linux-x64_1.22.7.tar.gz`
  - pre (`1.22.0-pre.1`): `gamefiles/pre/vs_server_linux-x64_1.22.0-pre.1.tar.gz`
  - RC (`1.22.0-rc.10`): `gamefiles/unstable/vs_server_linux-x64_1.22.0-rc.10.tar.gz`
    (yes, release candidates live in the `unstable` directory)
- **No public checksums exist.**
- **Tarball layout (verified by listing `1.22.7`):** flat, no wrapper
  directory — `assets/`, `Lib/`, `Mods/`, `credits.txt`, `server.sh`,
  the .NET assemblies and the `VintagestoryServer` executable. ~10.6k
  entries per release, so extraction must run as a background job.

### Mod database API

- **API:** `https://mods.vintagestory.at/api`
- **Mod detail:** `GET https://mods.vintagestory.at/api/mod/{modid}`
- **Download redirect:** `GET https://mods.vintagestory.at/download/{fileid}`
  → 302 to the CDN file.
- **Mod search (documented V1 API):** `GET /api/mods`; supports `text`,
  `gameversion`/`gv`, `gameversions[]`, `tagids[]`, `author`, `orderby`, and
  `orderdirection`, but no documented page/limit parameters. Details and release
  metadata come from `/api/mod/{modid}`. Engrenage briefly caches the ordered
  listing and pages its detail lookups locally to bound upstream requests.
- **V2 API:** documented by the upstream repository but still marked in
  development. Verify endpoint behavior and response fixtures before choosing
  V1 or V2 for the implementation.
- **Caution:** honor the full download URI returned by the API rather than
  constructing a CDN URL. API response formats and available metadata must be
  verified against current fixtures during implementation.
