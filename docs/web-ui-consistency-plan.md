# Web UI Consistency Plan

## Goal

Reduce avoidable page-to-page visual and structural divergence while keeping layouts that serve distinct jobs (the console, auth interstitials, and full-screen errors) purpose-built.

## Guiding decisions

- Keep `AppLayout` as the authenticated application shell and `Page` / `PageHeader` / `PageStack` as the standard authenticated-page composition.
- Reuse existing UI primitives before adding new ones; add a new shared component only where repeated structure is concrete.
- Preserve behavior, responsive sizing, and accessibility while standardizing presentation.
- Treat this as a series of small, independently verifiable changes rather than a broad component taxonomy rewrite.

## Work items

1. [x] **Console heading:** use the shared `PageHeader` while preserving the console's full-height flex layout and terminal sizing.
2. [x] **Auth screens:** extract the common full-screen centered-card structure and title/subtitle treatment from Login and Change Password; keep the login-only language switcher optional and preserve each form's behavior.
3. [x] **Logs filters:** replace locally styled native filter fields with the existing form-system fields where they fit; preserve compact responsive grid layout and native date-time controls.
4. [x] **Dashboard card:** compare the local status cards with `Panel`; use or minimally generalize `Panel` so all dashboard cards share the same visual shell without weakening its live-status presentation.
5. [x] **Error states:** align `NotFound` and the root `ErrorPage` on shared status-message structure where practical, while preserving their different shell context, actions, and severity styling.
6. [x] **Spacing ownership:** document and apply the intended responsibilities of `Page`, `PageStack`, `PanelGrid`, and panel-internal spacing; avoid adding wrappers that only duplicate spacing.

## Spacing conventions

- `AppLayout` owns the authenticated shell and scroll viewport; individual pages do not recreate it.
- `Page` owns standard page-level heading-to-content rhythm. Use `className` only when a specialized content layout needs a different outer rhythm.
- `PageStack` owns vertical spacing between peer sections within a page; it should not wrap dialogs or portal-only UI merely to add spacing.
- `PanelGrid` owns grid columns and gaps between panels. `Panel` owns its card surface, padding, title/description spacing, content offset, and action footer.
- A feature component owns internal spacing for its own controls and content; page wrappers should not compensate for it with extra nested gaps.

## Validation

After each work item, run focused web checks where practical. At completion run:

- `npm run test -w web`
- `npm run lint -w web`
- `npm run build -w web`
- `npx prettier --check` on changed files

Review the changed pages at a narrow mobile width and a desktop width, with particular attention to Logs overflow and Console terminal height.
