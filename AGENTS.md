# Engrenage project guidance

Engrenage is an admin-only Vintage Story server dashboard. A Rust binary provides an axum REST/WebSocket API and serves an on-disk React SPA. Releases ship one tar.gz containing the binary and compiled frontend.

## Instruction scope

This file owns the overall architecture, cross-project contracts, and shared workflow. Read the relevant area guidance before working there; cross-cutting changes require all affected guides.

- [`crates/AGENTS.md`](crates/AGENTS.md) — Rust architecture, quality, security, async lifecycle, and tests. Also applies when changing root Cargo manifests or the Rust toolchain.
- [`web/AGENTS.md`](web/AGENTS.md) — React/TypeScript, design-system reuse, mobile-first UI, accessibility, performance, and frontend verification.
- [`e2e/AGENTS.md`](e2e/AGENTS.md) — Playwright, test-server setup, shared-state constraints, browser assertions, and full-stack verification.

Keep area-specific details in those files rather than duplicating them here. Keep the guidance consistent when changing architecture, commands, or contracts.

## Overall architecture

```text
Browser: React SPA
    ↕ REST requests and WebSocket messages
engrenage: axum adapters, auth, boot, service wiring, static assets
    ├── gameserver: server use cases and lifecycle coordination
    │   ├── system: OS process control
    │   └── downloader: upstream assets and archive extraction
    ├── bridge: protocol, console history, status broadcasting
    ├── config: validated TOML configuration and file storage
    └── db: typed SQLite repositories and migrations
```

This is a responsibility map, not an exhaustive dependency graph: services also use configuration and persistence. Dependencies point toward lower-level capabilities; domain services do not depend on HTTP adapters. `engrenage` wires the services and translates between transport and domain types.

- `crates/*` — Cargo workspace, edition 2024, resolver 3.
- `web/` — React 19, Vite, TypeScript, Tailwind; private npm workspace. Pages compose feature UI and shared design-system components.
- `e2e/` — private npm workspace running Playwright against the built SPA and actual backend, with a controlled fake game-server process.
- `scripts/` — development/release automation and test fixtures.
- `.github/workflows/` — CI and release gates; consult these and package scripts for exact commands.
- `docs/references.md` — verified upstream references. Consult before implementing server-domain behavior.
- `data/` — runtime state, including SQLite and managed server files; not source. Build output such as `target/` and `web/dist/` is generated.

## Global engineering guidelines

- Prefer small, coherent changes with clear ownership and explicit failures. Split by responsibility and reuse existing abstractions before introducing new ones; optimize measured bottlenecks rather than adding speculative complexity.
- Follow surrounding conventions, but do not replicate known flaws. Keep unrelated refactors out of feature/fix work and preserve existing user changes.
- Keep contracts aligned across Rust routes, `web/src/api/`, WebSocket messages, UI states, and e2e fixtures. The TypeScript client is hand-written; there is no code generation.
- Validate and authorize on the backend. UI guards are usability features, not security boundaries. Keep credentials and session data out of source, logs, and browser-visible configuration.
- Preserve user data through migrations and explicit recovery paths. Treat filesystem/process effects and persistent state as one workflow with failure handling, not as independently successful operations.
- Prefer useful, concise diagnostics and UI feedback. Record technical context with backend `tracing`; present actionable messages to users without leaking internals.
- Keep code comments concise and plain: explain non-obvious intent, constraints, or trade-offs rather than restating the code. Avoid verbose narratives and unnecessarily complex wording.
- Test observable behavior at the lowest useful layer: Rust unit/integration tests for services and adapters, Vitest for frontend logic/contracts, and Playwright for browser/full-stack flows. Add regression coverage for substantive bugs.
- Update relevant documentation and fixtures with behavior changes. Report what changed, checks actually run, and unresolved blockers; do not claim verification that was not performed.

## Cross-project contracts

- **Static assets are loaded from disk, not embedded.** The packaged binary expects `web/dist` next to it. Use `--assets-dir web/dist` with the debug binary or run Vite separately. `cargo build` does not build the frontend.
- **Installation and assignment are separate.** A version download extracts into `runners/<version>/` and consumes the archive on success or failure; repair is re-download. Assignment is a pure switch gated on an extracted folder (`version_not_installed` otherwise). The Download action supports retries for acquired versions; housekeeping removes tarball and runner folder together.
- **Authentication is shared across HTTP and WebSocket flows.** Preserve login, forced-password-change, logout, session invalidation, and audit behavior when changing either side of the API.
- **The project version lives only in the Cargo workspace.** npm packages are private and version-less; never add package versions for release bookkeeping.

## Development and commands

Use `nix develop` for the pinned Rust toolchain from `rust-toolchain.toml` and the provided node, sqlite, chromium, bacon, and git-cliff tools. Run the following from the repository root.

- `npm ci` — install npm workspace dependencies from the lockfile.
- `npm run dev:backend` — backend via bacon; defaults to `127.0.0.1:8080`.
- `npm run dev:frontend` — Vite with `/api` and `/health` proxied to the backend. Development needs both processes; debug builds can run without on-disk SPA assets.
- `npm run build` — build the SPA first, then the Rust binary.
- `npm run test` — Rust unit/integration/doc tests, then web Vitest tests.
- `npm run lint` — web ESLint, then Rust Clippy with warnings denied.
- `npm run test:e2e` — Playwright; its `webServer` builds and launches the full stack. Setup constraints and Chromium selection are in `e2e/AGENTS.md`.
- `npm run prettier` / `npm run prettier:check` — format/check supported repository files.
- `cargo fmt --check` — check Rust formatting separately.

Backend configuration is in optional `engrenage.toml`; `--config` and `--listen` provide overrides. Toolchain changes also require `nix flake update rust-overlay`.

## Verification gates

- Rust: `cargo fmt --check` → `cargo clippy --all-targets -- -D warnings` → `cargo test --workspace`.
- Web: `npm run prettier:check` → `npm run test -w web` → `npm run lint -w web` → `npm run build -w web` (TypeScript check + Vite build).
- E2E: relevant focused tests while iterating; full `npm run test:e2e` for harness changes and cross-cutting browser/backend flows.
- Run affected-area checks before handoff and match CI gates before pushing. Documentation-only changes need formatting and reference review rather than rebuilding the application.
- `.github/workflows/ci.yml` runs backend/web checks on configured pushes and PRs; e2e is a PR-to-`main` gate. `release.yml` also runs e2e for `v*` tags and manual dispatch, before packaging tagged releases.

## Git and releases

- Trunk-based workflow: short-lived `feat/<name>` branches, squash-merge PRs into `main`.
- Commits must follow Conventional Commits (`feat:`, `fix:`, `chore:`, etc.) with a clear, concise subject. Add a description/body only when necessary to explain non-obvious context or consequences; avoid verbose summaries, redundant detail, and unnecessary complexity.
- git-cliff generates release notes from commits; there is no `CHANGELOG.md`. Preview with `git cliff --current --strip all`.
- Bump versions with `npm run bump -- <version>` (`scripts/bump.sh` updates crate manifests and workspace member versions in `Cargo.lock`).
- Release sequence: bump → commit `chore: bump version to <version>` → tag `v<version>` → push the commit and tag. `release.yml` runs e2e, builds the SPA and release binary, and attaches the archive and release notes.
- Release candidates stay on trunk: tag `vX.Y.Z-rc.N` on `main`, continue fixes through normal branches, and iterate RCs or cut the final tag when green. No release-candidate branch.
- RCs use GitHub-generated pre-release notes; final git-cliff notes aggregate RC content via `cliff.toml` `ignore_tags`.
- `npm run package:release` packages the already-built release binary and SPA; it does not replace the build or verification steps.
