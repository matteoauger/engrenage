# Rust workspace guidance

Applies to all crates alongside the repository-root `AGENTS.md`. Run commands from the repository root in `nix develop`; use the pinned toolchain in `rust-toolchain.toml`.

## Engineering approach

- Prioritize correctness, clarity, and maintainability. Solve the current requirement with the smallest coherent change; improve nearby structure when it helps that change.
- Reuse existing code and dependencies before adding abstractions or crates. Introduce traits, builders, generics, or new crates when they represent a real boundary or remove meaningful complexity, not hypothetical future flexibility.
- Avoid obvious waste (unbounded reads, repeated queries, unnecessary large clones). Profile representative release builds before adding caches, parallelism, or low-level optimizations.
- Treat existing code as context, not proof of good practice. Apply these rules to new and changed code without turning every task into a workspace-wide rewrite.

## Architecture and ownership

- **`engrenage`** is the composition root and HTTP/WebSocket adapter: boot, service wiring, auth, routes, framing, and API error mapping. Keep `main.rs` thin and preserve in-process testing through `run()` and `build_router`.
- **`gameserver`** owns server use cases: lifecycle coordination, installation, version assignment, recovery, logs, players, and mods. It coordinates lower-level services and repositories; it must not depend on axum or `engrenage`.
- **`system`** owns OS process mechanics: spawn/wait, stdin, capture files, metrics, and graceful/forced shutdown. Pass explicit process configuration; do not make it resolve assigned versions or application settings.
- **`bridge`** owns the framework-independent WebSocket protocol, console history/tailing, and status broadcasting. Feed it protocol snapshots; do not add dependencies on `engrenage`, `gameserver`, or `system`.
- **`downloader`** owns upstream asset I/O. Keep generic streaming/atomic download and archive extraction separate from server/mod domain metadata and URL handling. Installation policy belongs in `gameserver`.
- **`config`** owns the TOML model, defaults, validation, and on-disk configuration store. Keep it independent of HTTP, SQLite, and server lifecycle. Upstream implementation details belong in `downloader`.
- **`db`** is the sole owner of SQL, migrations, and typed repository functions over `rusqlite`. Other crates call repositories; do not expose raw connections or scatter queries into feature code.
- Keep handlers thin: extract and validate transport input, authorize, call the owning service, map the result. Domain decisions must remain usable without HTTP.
- Pass the smallest useful dependency to a function or service rather than the whole application state. Keep shared rules in their owning module; avoid circular dependencies and generic `utils` dumping grounds.
- Keep database state changes that must succeed together in a transaction. For workflows spanning the DB, filesystem, and processes, make intermediate states, cleanup, and retry/recovery explicit; a database transaction cannot roll back external effects.
- Preserve installation lifecycle records in `db::installations`, including extracted folder size. Follow the download/assignment contract in the root instructions and consult `docs/references.md` before changing server-domain behavior.

## Responsibility splitting and file size

- A module, type, or function should have a clear purpose. Separate transport handling, orchestration, persistence, and OS/upstream I/O rather than growing one catch-all implementation.
- Keep `lib.rs` and `mod.rs` focused on exports, module documentation, and small amounts of wiring. Name feature modules after responsibilities, not arbitrary chunks such as `part2`.
- Aim for production source files of a few hundred lines. Around **500 lines of production code** is a prompt to review and split cohesive responsibilities before extending the file, not a hard cap. Consider inline tests separately; a large test section does not justify fragmenting a cohesive implementation.
- Split long functions when they mix responsibilities, obscure state transitions, or require deeply nested control flow. Prefer early returns and meaningful helpers; do not extract trivial wrappers just to satisfy a line count.
- Keep implementation details private; use `pub(crate)` when crate-local access is enough. Do not widen visibility solely to make integration tests reach internals.
- Share repeated domain decisions, not merely similar-looking code. Small duplication is preferable to a helper with mode flags and unrelated branches.

## Rust quality and errors

- Use idiomatic names and let `rustfmt` handle formatting. Choose loops, iterators, and pattern matching for readability rather than enforcing one style everywhere.
- Borrow when the caller retains ownership (`&str`, `&Path`, `&[T]`); take ownership when the callee needs it. Cloning for owned snapshots or shared handles is fine; avoid complex lifetimes just to eliminate a cheap clone.
- Use enums for meaningful states and newtypes where mixing identifiers or units would cause bugs. Prefer `Option` to sentinel values and validated constructors to repeatedly checking the same invariant.
- Return `Result` for fallible operations and propagate with `?`. Use typed errors, generally `thiserror`, where callers need to distinguish failures; reserve `anyhow` for application/bootstrap context rather than domain contracts.
- Library code must not use `unwrap`, `expect`, or `unwrap_or_default`. Tests may use them. Do not replace these with hidden panics or silent fallbacks; handle absence and failure explicitly.
- Do not silently discard errors with `.ok()` or `let _ =` unless failure is intentionally harmless and the reason is clear. Cleanup should preserve the original error while reporting relevant cleanup failures.
- Map errors to stable API codes/statuses at the adapter boundary. Preserve source errors for diagnostics without returning internal paths, SQL, or secrets to clients.
- Use structured `tracing` events with useful operation identifiers. Log failures where they are handled rather than at every propagation layer; remove debug prints and `dbg!`.
- Document public APIs with concise rustdoc covering purpose, important errors, side effects, and lifecycle/cancellation guarantees where relevant. Comments should explain non-obvious constraints and decisions, not narrate the code.

## Async work and resource lifecycle

- Do not block Tokio workers with synchronous filesystem/archive work, SQLite access, password hashing, or other substantial CPU work. Use the existing blocking boundary (`Db` already wraps queries) or bounded `spawn_blocking` work.
- Keep lock scopes short. Do not hold synchronous mutex guards across `.await`; avoid holding any shared-state lock during slow I/O unless serialization is intentional and documented.
- Choose synchronization based on ownership and access patterns. A simple mutex is often sufficient; do not default to `RwLock`, lock-free structures, or extra tasks without a concrete benefit.
- Give spawned tasks an owner, a shutdown/cancellation path, and error handling. Bound queues and concurrent expensive work; account for slow WebSocket consumers and disconnected clients.
- Use explicit timeouts for network operations and process shutdown. Dropping an async future or timing out does not necessarily stop a child process or a started blocking task; ensure cleanup and state reconciliation still happen.
- Serialize conflicting lifecycle operations so concurrent start/stop/install/delete requests cannot corrupt state. Reap child processes and release files, temporary directories, and task resources on failure as well as success.

## Practical security

- This is an admin tool with process and filesystem privileges. Enforce authentication/authorization on the backend, including WebSocket upgrades and state-changing routes; never rely on UI visibility. Preserve existing cookie, origin/CSRF, session expiry, and invalidation protections.
- Preserve Argon2id password hashing, cryptographically secure session-token generation, SHA-256 token storage, the opaque HttpOnly `engrenage_session` cookie, and audit records for login/logout/password events. Use established libraries for cryptography.
- Keep credentials out of source, logs, errors, and serialized responses. Account for derived `Debug` and tracing instrumentation capturing secrets; use the existing configuration/bootstrap mechanism instead of inventing a second secret store.
- Validate external input at trust boundaries, even from authenticated users or upstream APIs. Bound request/message sizes, pagination, downloads, extraction output, and expensive concurrent operations as appropriate to the feature.
- Treat path components and archive entries as untrusted. Prevent absolute-path and `..` escapes, symlink/hard-link escapes, and writes/deletions outside the intended managed directory; a string-prefix check is not sufficient.
- Launch processes with an explicit executable and argument vector, not interpolated shell commands. Preserve intentional admin-configured command overrides without letting ordinary input become shell syntax.
- Parameterize SQL values. Validate dynamic identifiers or sort choices against a fixed set; keep schema changes in migrations and preserve existing user data.
- Keep TLS verification enabled. Constrain upstream destinations and redirects according to the feature's trusted sources. Recorded download hashes are change-detection metadata, not proof of authenticity without a trusted expected digest.
- Prefer safe Rust. Isolate unavoidable `unsafe` at the smallest OS/FFI boundary and document the specific safety invariants and how callers uphold them.
- For new dependencies, consider maintenance, required features, transitive cost, and known advisories. Reuse workspace dependencies and update `Cargo.lock` intentionally; do not add a library for functionality the standard library already handles clearly.

## Tests and verification

- Test behavior and failure modes proportional to the change, not every getter or implementation detail. Bug fixes should normally include a regression test; prioritize authorization, validation, lifecycle transitions, persistence, cleanup, and recovery.
- Keep unit tests inline under `#[cfg(test)]`; put integration tests in each crate's `tests/` against public APIs. Exercise axum routers in-process; Playwright covers the shipped binary and full stack.
- Prefer real isolated SQLite databases, temporary directories, and controlled child processes where they verify the boundary. Use local HTTP fixtures/fakes for upstream services; tests should not depend on public networks or a real Vintage Story installation.
- Make tests independent and safe to run in parallel. Avoid shared data paths, fixed ports, and global environment mutation. Use observable readiness with deadlines instead of arbitrary sleeps, and clean up spawned tasks/processes.
- Name tests for the expected behavior. Multiple assertions are useful when they verify one outcome; keep actions and expectations visible rather than hiding them in elaborate helpers.
- During development, run `cargo test -p <crate>` for affected crates. Before handing off Rust code changes, run the backend CI checks from the repository root:

    ```sh
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test --workspace
    ```

- Run relevant web/e2e checks when changing shared API contracts or full-stack behavior, as described in the root instructions. Documentation-only changes need formatting/link review rather than recompiling the workspace.
- Fix warnings rather than suppressing them broadly. Any necessary lint exception should be narrowly scoped and explain why it is appropriate.
- Report checks actually run and any blockers. After changing the toolchain channel, run `nix flake update rust-overlay`.
