# External references

External documentation relevant to this project.

## VintageStory
- [VintageStory server hosting](https://wiki.vintagestory.at/Guide:Dedicated_Server#Dedicated_server_on_Linux)
- [VintageStory Server commands list](https://wiki.vintagestory.at/List_of_server_commands)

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
  `orderdirection`. Details and release metadata come from `/api/mod/{modid}`.
- **V2 API:** documented by the upstream repository but still marked in
  development. Verify endpoint behavior and response fixtures before choosing
  V1 or V2 for the implementation.
- **Caution:** honor the full download URI returned by the API rather than
  constructing a CDN URL. API response formats and available metadata must be
  verified against current fixtures during implementation.
