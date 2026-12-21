# AGENTS.md

Vintage Story server dashboard: a Rust binary (axum REST + WebSocket) serving an on-disk vanilla React SPA. Releases ship one tar.gz archive containing the binary and compiled frontend. Admin-only tool.

## Layout

- `crates/*` — Cargo workspace (edition 2024, `resolver = "3"`):
    - `engrenage` — API/webserver adapter and composition root: axum routes, auth, WebSocket framing, app state, config/DB boot, and service wiring. Lib + thin bin so `run()` and `build_router` are integration-testable in-process.
    - `gameserver` — framework-independent server services: process lifecycle, version assignment/discovery, downloads, extraction/install, recovery, and server-domain errors. Depends on `system`, `downloader`, `config`, and `db`; never on `engrenage` or axum.
    - `system` — OS child-process control: spawn/wait, stdin, capture-file creation, and signal-based graceful/forced shutdown. It knows process configuration, not assigned versions or application config.
    - `bridge` — framework-independent WebSocket protocol, console log tail/history, and status broadcast. Status polling consumes protocol snapshots; it does not depend on `engrenage`, `gameserver`, or `system`.
    - `downloader` — upstream I/O for Vintage Story assets: generic download `engine` (streaming, SHA-256, atomic placement), generic `extract` (tar.gz into a destination dir, placed atomically) + domain submodules on top (`server` tarballs implemented; `mods` planned, reuses the engine — see docs/references.md).
    - A server version download auto-extracts its tarball into `runners/<version>/` and consumes the archive either way — success or failure; repair is re-download (`gameserver::install`; lifecycle rows in `db::installations`, folder size recorded at extraction). Assigning a version is a pure switch, gated on the extracted folder (`version_not_installed` otherwise); the Download button re-downloads already-acquired versions (retry for failed downloads/extractions); housekeeping deletes tarball + runner folder together.
- `web/` — React 19 + Vite + TypeScript + Tailwind SPA. npm workspace.
- `e2e/` — Playwright suite. npm workspace.
- `data/` — runtime state dir (SQLite db), not source.

## Dev environment

- Use `nix develop` — it pins the Rust toolchain from `rust-toolchain.toml` (1.100.0) and provides node, sqlite, chromium, bacon, git-cliff.
- Backend defaults to `127.0.0.1:8080`; config file is `engrenage.toml` (optional, `--config`/`--listen` override).
- Dev flow needs **two** processes: `npm run dev:backend` (bacon) and `npm run dev:frontend` (Vite proxies `/api` and `/health` to the backend). Debug builds can run without on-disk SPA assets.

## Commands

Root npm scripts wrap everything:

- `npm run lint` — web ESLint + `cargo clippy --all-targets -- -D warnings`
- `npm run test` — `cargo test` (unit + integration)
- `npm run build` — **builds web first, then cargo** (order matters, see gotcha below)
- `npm run test:e2e` — Playwright
- `npm run prettier` / `prettier:check` — formats the whole repo (no semicolons, single quotes)
- `cargo fmt --check` — must pass; CI gates on it

Focused runs:

- One Rust crate: `cargo test -p engrenage` (or `gameserver` / `system` / `bridge` / `downloader`)
- One Playwright test: `npm run test:e2e -- -g "<test name>"` (from repo root) or run inside `e2e/`

CI parity (`.github/workflows/ci.yml`): Rust side = fmt → clippy → `cargo test --workspace`; web side = `prettier:check` → vitest (`npm run test -w web`) → eslint → `tsc -b && vite build`. Match all of these locally before pushing. E2E only runs on PRs to `main` and on `v*` tags (it's a merge/release gate, not a push gate).

## Gotchas

- **The SPA is loaded from disk.** The packaged binary expects `web/dist` next to it; use `--assets-dir web/dist` when running the debug binary locally without the archive (or run Vite separately). `cargo build` does not depend on the web build. `npm run package:release` packages the release binary and built SPA.
- E2E launches the full stack itself via Playwright's `webServer` (temp config file, `ENGRENAGE_BOOTSTRAP_PASSWORD=engrenage-e2e-password` for a known admin). It prefers a `chromium` on `PATH` locally — required on NixOS, where the Playwright-bundled browser can't launch. `E2E_CHROMIUM_PATH` overrides.
- Rust tests: unit tests inline (`#[cfg(test)]`), integration tests in `tests/` per crate against the public API. No black-box binary tests — the Playwright layer covers the real artifact.
- **SQL lives only in the `db` module** (`db::accounts`, `db::sessions`, `db::audit`, `db::migrate`) as typed repository functions over `rusqlite`. Feature modules (`auth`, routes) must not contain SQL — they call repositories.
- Auth details to preserve when touching auth code: argon2id passwords, session tokens stored **hashed** (SHA-256), opaque token in HttpOnly cookie `engrenage_session`, audit log rows for login/logout/password events.
- After bumping the toolchain channel in `rust-toolchain.toml`, run `nix flake update rust-overlay`.

## External references

- `docs/references.md` — official Vintage Story docs (dedicated server hosting, server commands). Consult before implementing server-domain features.

## Workflow

- Trunk-based: short-lived `feat/<name>` branches, squash-merge PRs into `main`.
- **Conventional commits** (`feat:`, `fix:`, `chore:` …) — the changelog and release notes are generated from them by git-cliff at tag time; there is no `CHANGELOG.md`. Preview: `git cliff --current --strip all`.
- Semantic-ish versioning from milestone tags (`v0.x`); commits must be structured for changelog extraction.
- **The project version lives only in the Cargo workspace.** npm packages are private and version-less (never publish; nothing reads their version). Bump everything with `npm run bump -- <version>` (`scripts/bump.sh`: rewrites `^version` in every `crates/*/Cargo.toml`, refreshes member versions in `Cargo.lock`).
- **Pre-releases: trunk RCs, no branch.** Tag `vX.Y.Z-rc.N` directly on `main` (via a `chore: bump version to X.Y.Z-rc.N` commit); `release.yml` runs e2e, packages the binary and SPA, and attaches the archive as a GitHub **pre-release** with auto-generated notes. Keep fixing on `main` via normal branches; iterate `-rc.N` or cut the final `vX.Y.Z` when green. Final release notes aggregate all RC content (`cliff.toml` `ignore_tags`).
- **Release = commit → tag.** `npm run bump -- <ver>` → commit `chore: bump version to <ver>` → `git tag vX.Y.Z` → push the tag. `release.yml` runs e2e first, then builds the SPA + release binary and attaches the archive to the GitHub Release with git-cliff notes. No pre-release branch for ordinary tags.

## Code quality expectations

- Small reusable components, clear separation of responsibilities, robust to errors, clear `tracing` logging on the backend.
- **UI work is responsive by default**: mobile-first Tailwind (base styles target phones; `sm:`/`lg:`/`xl:` scale up). Check layouts at ~375px and desktop widths before shipping — the drawer-style sidebar in `AppLayout` is the reference pattern.
- **Use the web design system first**: check `web/src/components/ui/` for an existing primitive before building one-off UI. Shared, reusable patterns belong in the design system and should be completed in the same change (API, accessibility semantics, responsive defaults, tests, and consumer migration); avoid parallel bespoke versions.
- **Use `Title` for web headings and subtitles**: `web/src/components/ui/Title.tsx` maps `level="h1"` through `"h6"` to matching semantic heading elements and `level="sub"` to supporting paragraph text. Base typography comes from the level; use its `className` override only for intentional exceptions. Do not add raw `<h1>`–`<h6>` elements elsewhere in the SPA.
- Keep components focused: pages should compose feature components, and components over 500 lines should be split by responsibility rather than extended further.
- Library code must not use `unwrap`/`expect`/`unwrap_or_default`: propagate typed errors instead. Tests may use them (a panicking test is the point).
- Keep the hand-written TypeScript API client in `web/src/api/` consistent with the axum routes (no codegen).
