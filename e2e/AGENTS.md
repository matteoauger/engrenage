# End-to-end testing guidance

Applies to `e2e/` alongside the repository-root `AGENTS.md`. Also read this before changing the test-server fixture or e2e workflow setup.

## Purpose and coverage

- Use Playwright to verify user-visible flows through the built SPA and real axum backend: authentication, navigation, configuration, lifecycle controls, WebSocket updates, and browser behavior.
- The harness uses a debug Rust binary and built frontend served from disk. It exercises application integration, not the contents of the final release archive.
- Keep pure transformations and exhaustive domain edge cases in Rust/Vitest tests. E2E coverage should prove important boundaries and workflows rather than repeat every lower-level assertion.
- Use the real backend for the behavior under test. Targeted HTTP/WebSocket mocks are appropriate for deterministic UI states or hard-to-trigger failures; make their scope clear and do not describe mocked coverage as backend verification.
- Avoid public upstream services, real game installations, and downloads in routine tests. Use `scripts/fixtures/fake-vs-server.sh` for process/console behavior; extend it only with controlled behavior needed by a test.

## Harness and environment

- `playwright.config.ts` owns setup. Its `webServer` builds the frontend and backend, writes a throwaway TOML config, starts the backend at `http://127.0.0.1:8765`, and waits for `/health`.
- Current resources are `/tmp/engrenage-e2e-data`, `/tmp/engrenage-e2e.toml`, and game-server port `43243`. The startup command deletes the test data directory. Keep destructive cleanup limited to known test-owned resources; never point the harness at real user data.
- The fake process is selected through `[server].child_command`; graceful-stop timeout is two seconds. Lifecycle tests still need the application's version/assignment preconditions.
- `ENGRENAGE_BOOTSTRAP_PASSWORD=engrenage-e2e-password` supplies test-only admin credentials. Fresh databases require a password change; reused databases may already have consumed that flag.
- `E2E_CHROMIUM_PATH` wins everywhere. Locally, Chromium on `PATH` is preferred, then the bundled browser. In CI, the bundled browser is used unless explicitly overridden; workflows install it with `--with-deps`.
- Use `nix develop` on NixOS: its Chromium works natively, unlike the generic bundled executable.
- Locale is pinned to `en-US` because tests assert English accessible names and UI text. Set locale/language deliberately when testing translations.

## Shared state and isolation

- **Keep `workers: 1` for the current harness.** Tests share one admin account, backend, database, data directory, and process. Separate browser contexts do not isolate backend state.
- Do not enable parallel workers, sharding, or simultaneous suite invocations until those shared resources are isolated per run/worker. A second invocation can delete or mutate the first run's state.
- Existing specs contain ordering assumptions. Do not rely on filename order for new tests; establish required state explicitly so a focused test can run on its own.
- Prefer API setup for prerequisites unrelated to the behavior under test. Use browser login when testing authentication itself; use `page.request` when setup needs the page context's session cookies.
- Assert setup/cleanup responses, not just the UI action afterward. Do not continue with a failed login, assignment, or configuration update.
- Restore changed passwords, settings, assignments, and running processes in fixtures or `try/finally`, including after assertion failures. Keep cleanup failures visible without obscuring the original failure.
- Prefer application APIs for seeding. If a necessary fixture uses direct SQLite/filesystem setup, keep it minimal, confined to test resources, and consistent with schema and lifecycle invariants. It must not bypass the behavior the test claims to verify.
- Local runs reuse a server already listening on the test port; CI starts fresh. A reused server may have stale assets/code and consumed bootstrap state. Use a fresh harness-owned server when verifying startup, forced-password-change, or changed application code.
- Do not treat a conditional reused-state branch as proof that the fresh-state behavior ran. State the relevant setup when reporting results.

## Readable, reliable tests

- Organize specs by feature or workflow under `tests/`, with descriptive test names. Keep each test focused on one coherent outcome; several assertions are appropriate to prove it.
- Split large specs by responsibility. Extract shared login/setup/cleanup into small typed helpers or fixtures when it removes meaningful duplication; keep the tested action and expected result visible in the spec.
- Prefer `getByRole`, `getByLabel`, and scoped accessible names. Use stable test IDs when semantics cannot identify a target; avoid styling classes, positional selectors, and DOM-depth assumptions.
- Scope ambiguous controls to their dialog, navigation, or section instead of silencing strict locator errors with `.first()` or arbitrary `.nth()`.
- Await Playwright actions and use auto-retrying assertions (`await expect(locator)...`). Use `expect.poll` for eventually consistent external observations rather than snapshotting state immediately.
- Register response/event waits before the action that triggers them. Wait for a meaningful UI state or protocol event, not arbitrary sleeps or `networkidle` in an app with polling/WebSockets.
- Keep timeouts bounded and tied to the operation. Diagnose readiness, races, or missing cleanup before increasing the global timeout or adding retries.
- Assert actual outcomes. For example, a restart test should prove a new lifecycle transition/process rather than merely observe the same pre-existing “running” label.
- Avoid forced clicks and script-driven DOM manipulation that bypass real user interaction. `page.evaluate` is appropriate for browser-only measurements, not altering app internals to make a test pass.
- Keep mocked payloads aligned with current API/WS contracts, and install routes before the triggering request. Mock only the boundary needed for the scenario.

## Responsive UI and accessibility

- Cover affected critical flows at approximately 375px and a desktop viewport. Verify controls remain reachable, dialogs fit, navigation works, and there is no unintended page-wide horizontal overflow.
- Test keyboard-only behavior for shared interactive controls: focus visibility/order, opening, selection, dismissal, and focus restoration as relevant.
- Prefer semantic assertions for names, roles, labels, disabled/pending/error states, and announcements. Successful pointer clicks alone do not prove keyboard or screen-reader usability.
- Use geometry assertions only when layout is the behavior being tested; wait for stable content and avoid brittle exact pixel values where rounding is irrelevant.
- Screenshots can supplement behavior checks. Do not replace meaningful assertions with large snapshots or approve visual updates without reviewing the change.

## Running and diagnosing

Run from the repository root in `nix develop`:

```sh
npm run test:e2e
npm run test:e2e -- -g "<test name>"
npm run test:e2e -- tests/nav.spec.ts
npm run test:e2e -- -g "<test name>" --headed
npm run test:e2e -- -g "<test name>" --trace on
```

- Cold startup may include both Vite and Cargo builds; the harness allows 420 seconds for startup and 30 seconds per test. Distinguish build/startup failures from assertion failures.
- Review Playwright failure output, backend logs, and trace artifacts before changing assertions. Reproduce the failing test alone, then run related coverage to detect state interactions.
- Run affected specs after test changes. Run the full suite after harness, shared-fixture, authentication-setup, or cross-cutting changes. Report exactly what ran and whether a fresh or reused server mattered.
- Run `npm run prettier:check` for repository formatting. There is currently no dedicated e2e ESLint/typecheck script; Playwright transpilation is not a TypeScript typecheck. Do not claim web lint/build validates these specs.
- Do not commit generated `test-results/`, traces, reports, browser state, or test data. Review artifacts for session data before sharing.
- Documentation-only changes need formatting and command/reference review, not a full-stack run. Keep `playwright.config.ts`, package scripts, and workflow files authoritative when documenting harness behavior.
