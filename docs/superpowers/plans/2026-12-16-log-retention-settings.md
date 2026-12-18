# Log Retention Settings Implementation Plan

> **For agentic workers:** Implement inline task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the misleading persistent-logs setting and retain logs consistently, while limiting retention choices to 1, 3, 6, 12, or 24 months.

**Architecture:** Remove `persistent_logs` from the active configuration model and settings API, and always assign each server run its own log directory. Preserve support for existing 1–24 month config values while restricting new settings API updates and UI choices to 1, 3, 6, 12, or 24 months. Update the settings UI, Logs page status copy, locales, and tests together.

**Tech Stack:** Rust config/gameserver/axum, React/TypeScript, i18next JSON locales, Cargo tests, Playwright.

---

### Task 1: Make run-specific logging unconditional

**Files:**
- Modify: `crates/gameserver/src/lifecycle/server_manager.rs`
- Modify: `crates/engrenage/tests/server_lifecycle.rs`
- Modify: `crates/engrenage/tests/logs.rs`

- [x] Update launch configuration to always call `create_run_log_dir(&config)` and pass the resulting path to `build_launch_config`.
- [x] Remove test setup that sets `persistent_logs`; keep coverage asserting each run has a unique log directory.
- [x] Run `nix develop -c cargo test -p gameserver -p engrenage`.

### Task 2: Remove persistence from configuration and settings API

**Files:**
- Modify: `crates/config/src/lib.rs`
- Modify: `crates/engrenage/src/routes/settings.rs`
- Modify: `crates/engrenage/tests/settings.rs`

- [x] Remove `persistent_logs` from `ServerConfig`, its default, route response/input types, config edits, and audit details.
- [x] Keep old TOML files loadable when they still contain `persistent_logs`, and add a config regression test for compatibility.
- [x] Preserve loading legacy retention values within 1–24 months while validating new PATCH values against `{1, 3, 6, 12, 24}`; preserve the six-month default.
- [x] Update settings API tests so `persistentLogs` is no longer returned or accepted as a known patch field; cover each valid retention choice and reject an unsupported value such as 2.
- [x] Run `nix develop -c cargo test -p config -p engrenage`.

### Task 3: Replace persistence UI with preset retention selector

**Files:**
- Modify: `web/src/components/config/ServerSettingsPanel.tsx`
- Modify: `web/src/api/types.ts`
- Modify: `web/src/i18n/locales/en.json`
- Modify: `web/src/i18n/locales/de.json`
- Modify: `web/src/i18n/locales/es.json`
- Modify: `web/src/i18n/locales/fr.json`
- Modify: `web/src/i18n/locales/it.json`
- Modify: `web/src/i18n/locales/nl.json`

- [x] Remove the persistence draft, toggle, conditional disabling, and `persistentLogs` field from `SettingsResponse`.
- [x] Replace the numeric retention field with a select containing exactly 1, 3, 6, 12, and 24 months; preserve the selected value and save behavior.
- [x] Update localized retention descriptions and validation messages to explain the preset choices.
- [x] Run `nix develop -c npm run test -w web` and `nix develop -c npm run build -w web`.

### Task 4: Clarify the Logs page and E2E behavior

**Files:**
- Modify: `web/src/pages/LogsPage.tsx`
- Modify: all `web/src/i18n/locales/*.json` files
- Modify: `e2e/tests/logs.spec.ts`

- [x] Replace the persistence-on/off notice with text explaining that server logs are retained and pruned after the configured retention period.
- [x] Update settings E2E coverage to select/save a preset retention value and assert its persisted value.
- [x] Run focused settings and Logs E2E tests.

### Task 5: Validate the complete change

- [x] Run `nix develop -c cargo fmt --all -- --check`.
- [x] Run `nix develop -c cargo clippy --all-targets -- -D warnings`.
- [x] Run `nix develop -c cargo test --workspace`.
- [x] Run `nix develop -c npm run prettier:check`.
- [x] Run `nix develop -c npm run test -w web`.
- [x] Run `nix develop -c npm run build -w web`.
- [x] Run the focused settings and Logs E2E tests.
