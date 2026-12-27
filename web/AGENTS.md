# Web application guidance

Applies to `web/` alongside the repository-root `AGENTS.md`. This is a client-rendered React 19 + TypeScript + Vite SPA with Tailwind, React Router, TanStack Query, and i18next. Use the existing stack and patterns.

## Architecture and clean code

- Pages in `src/pages/` compose feature components; feature UI belongs in `src/components/<feature>/`. Shared presentation primitives belong in `src/components/ui/`, reusable stateful behavior in `src/hooks/`, and pure domain/formatting helpers in `src/lib/`.
- Keep transport and contracts in `src/api/`. Keep its hand-written types, endpoints, error codes, and WebSocket messages aligned with the Rust backend; TypeScript types do not validate runtime payloads.
- Keep each component and hook focused on one responsibility. Separate page orchestration, forms, tables, dialogs, and substantial data transformations when they can be understood independently.
- Aim for components of a few hundred lines or less. Split components over **500 lines** by responsibility before extending them; review smaller ones too when state, effects, and JSX become hard to follow. Do not create trivial wrappers or arbitrary file fragments just to reduce line count.
- Keep helpers close to their consumers until there is a real shared use. Prefer explicit props and composition to mode flags, giant configuration objects, or speculative abstractions.
- Use descriptive names, early returns, and straightforward control flow. Comment non-obvious decisions and constraints, not self-explanatory code. Remove dead code, debugging output, and stale comments.
- Preserve strict TypeScript checking. Prefer inferred local types and explicit prop/API contracts; use discriminated unions for mutually exclusive states. Use `unknown` and narrowing at uncertain boundaries instead of `any`, unsafe casts, or non-null assertions that hide missing cases.
- Use type-only imports where appropriate. Follow existing formatting: no semicolons, single quotes, and Prettier-managed layout.

## Design system first

- Before adding UI, inspect `src/components/ui/` and nearby consumers. Reuse `Button`, `Panel`, `PanelGrid`, `Chip`, `Alert`, `StatusMessage`, `Dialog`, `ConfirmDialog`, `Table`, `DataTable`, `SelectListbox`, and the form primitives where appropriate.
- If an existing primitive nearly fits, extend its API coherently rather than copying its markup or overriding internal styling from a page.
- If a missing pattern has a credible reuse elsewhere, add it to the design system in the same change. Keep domain-specific behavior in feature components; shared primitives should not fetch data or know about server/player/version rules.
- Complete shared-component changes end to end: a small typed API, sensible defaults, keyboard/focus behavior, accessible semantics, mobile layout, relevant tests, and migration of affected consumers. Avoid parallel bespoke implementations of the same pattern.
- Use semantic theme tokens from `src/index.css` (`bg-surface`, `text-text-muted`, `border-border`, etc.) and `src/lib/cn.ts` for class merging. Extend shared tokens/variants for recurring needs instead of scattering hard-coded colors or conflicting class overrides.
- **Use `Title` for headings and subtitles.** `level="h1"` through `"h6"` renders the matching semantic heading; `level="sub"` renders supporting paragraph text. Choose heading levels by document hierarchy, not font size. Use `className` overrides only for intentional exceptions; do not add raw `<h1>`–`<h6>` elsewhere in the SPA.

## Simple, concise UI

- Make the current state and primary action easy to find. Prefer clear hierarchy, familiar controls, and progressive disclosure over dense panels, repeated status badges, or decorative complexity.
- Keep labels and messages brief and specific. Avoid explanatory paragraphs that repeat headings, obvious button behavior, or information already visible nearby. Add help text only when it prevents a likely mistake or explains a real consequence.
- Use actionable errors: what failed and what the user can do next. Preserve input after failures and distinguish loading, empty, error, and disconnected states from valid zero/empty data.
- Prevent duplicate submissions and show pending feedback. Use confirmations for destructive or difficult-to-reverse actions, not routine interactions; clearly name the affected item and consequence.
- Reuse existing feedback patterns rather than showing the same success/error inline, in a banner, and in a toast simultaneously.
- Put user-facing text, including accessible labels and validation messages, through i18next. Update supported locale files together and preserve interpolation/pluralization. Allow for longer translations; avoid concatenating sentence fragments.

## Mobile-first layout

- Base Tailwind styles target phones; add `sm:`, `lg:`, and `xl:` enhancements as space permits. Use `AppLayout` and its drawer sidebar as the navigation reference.
- Prefer fluid widths, wrapping action groups, and stacked forms/cards on small screens. Avoid fixed widths/heights that clip content or require page-wide horizontal scrolling.
- Give dense tables/logs a deliberate small-screen treatment: prioritize essential data, use a localized scroll region when necessary, and keep actions reachable. Do not hide essential functionality on mobile.
- Make controls comfortably touchable, aiming for roughly 44px targets where practical. Do not depend on hover to reveal required information or actions.
- Check changed layouts at approximately **375px and desktop widths**, in light/dark themes, with long text and representative loading/error/empty states. Check zoom/reflow and ensure sticky controls, dialogs, and the on-screen keyboard do not obscure important content.

## Accessibility

- Aim for WCAG 2.2 AA in changed UI. Prefer native semantic elements: buttons for actions, links for navigation, proper form controls, and table headers for tabular data. Avoid clickable `div`s and unnecessary ARIA.
- Give every control an accessible name. Associate visible labels, descriptions, and errors with inputs; placeholders are not labels. Use appropriate input types, autocomplete, and input modes.
- Ensure all interactions work with the keyboard, with visible focus and a logical tab order. Dialogs must manage initial focus, contain focus while modal, support appropriate dismissal, and restore focus to the trigger.
- Use existing listbox/dialog primitives for complex interactions; when extending them, preserve expected arrow-key, Enter/Space, Escape, and focus behavior.
- Icon-only buttons need meaningful accessible labels; decorative icons should be hidden from assistive technology. Do not communicate status solely through color.
- Maintain readable contrast in both themes. Respect reduced-motion preferences and avoid motion that interferes with use.
- Announce important async status/error changes appropriately without making every log line or polling update a noisy live-region announcement. Keep loading and disabled states understandable to assistive technology.
- Verify semantics and keyboard behavior in a browser. Static markup assertions and a visually correct screenshot do not establish accessibility.

## React state and effects

- Keep render pure and state updates immutable. Use stable domain IDs as list keys; do not use random keys or array indices for reorderable lists.
- Keep transient UI state near its owner. Use TanStack Query for server state, existing shared providers for shared subscriptions, and URL parameters when filters/navigation should survive links or history. Avoid copying query data into component state unless it is an intentional editable draft.
- Derive values during render rather than synchronizing redundant state with effects. Handle user actions in event handlers; use effects to synchronize with external systems.
- Follow the Rules of Hooks and exhaustive dependency checks. Fix stale closures and lifecycle mistakes instead of disabling lint rules or adding dependencies that cause refetch/render loops.
- Clean up subscriptions, timers, event listeners, terminal instances, and requests when applicable. Handle stale responses and reconnection races; effects must tolerate React Strict Mode setup/cleanup.
- Define components at module scope rather than inside another component's render. Extract custom hooks when they clarify a real stateful responsibility, not to relocate an oversized component unchanged.

## Page and data performance

- Preserve lazy route loading in `src/router.tsx`. Keep heavy feature dependencies such as xterm in their route chunks; use dynamic imports for substantial optional UI with useful loading/error fallbacks.
- React Compiler is enabled in `vite.config.ts`. Write compiler-friendly, idiomatic React; add `memo`, `useMemo`, or `useCallback` only for a demonstrated need or external API contract, not around every value and handler.
- Fetch independent data concurrently and reuse consistent query keys to share cached results. Set freshness/refetch behavior deliberately; invalidate affected queries after mutations rather than reloading the whole page.
- Reuse existing WebSocket providers/hooks instead of opening a connection per widget. Bound retained history and batch high-frequency updates so logs/status streams do not continually rerender the entire page.
- Paginate or virtualize genuinely large collections when needed, preserving keyboard access and semantics. Keep search inputs responsive; debounce remote searches where appropriate and handle out-of-order results.
- Avoid expensive synchronous work in render and unnecessary whole-collection copies. Profile slow interactions before introducing complex caching or worker infrastructure.
- Reuse dependencies and import only needed functionality/icons. Review bundle impact when adding a package; avoid eager imports that pull feature-only code into the entry chunk.
- Size images appropriately, reserve layout space, and lazy-load offscreen images where useful. Avoid delaying essential above-the-fold content or preloading every asset.

## Browser safety and API behavior

- Render upstream names, logs, and error text as text. Avoid `dangerouslySetInnerHTML`; a genuine rich-HTML requirement needs a deliberate sanitization boundary.
- Keep credentials and session tokens out of JavaScript storage, logs, and URLs. Browser-delivered configuration, including `VITE_*` variables, is public.
- Use the shared API client/error translation and existing auth flow. Frontend validation and route guards improve UX; backend validation/authorization remain authoritative.
- Do not swallow failed mutations or show success before confirmation unless a deliberate optimistic update has rollback behavior. Handle expired sessions and transport failures consistently with existing consumers.

## Tests and verification

- Test behavior proportional to the change: domain transformations, state transitions, error mapping, shared-component contracts, and regressions. Avoid tests that merely mirror implementation or assert every Tailwind class.
- Vitest currently runs `src/**/*.test.ts` in a **Node** environment. Follow existing pure-logic and `react-dom/server` markup tests where suitable; `.test.tsx` and DOM interaction tests require explicit runner/environment support.
- Use Playwright in `e2e/` for real browser interactions, focus/keyboard behavior, responsive flows, and backend integration. Prefer accessible roles/names and observable outcomes to CSS selectors, arbitrary waits, or internal React state.
- Shared interactive primitives need coverage of relevant disabled/error states and keyboard/focus behavior. Use browser tests for interaction guarantees; static markup tests alone are insufficient.
- Keep tests isolated and deterministic; restore mocks, avoid public network dependencies, and exercise meaningful failure cases. Add regression tests for substantive bug fixes.
- Run commands from the repository root in `nix develop`. Before handing off web code changes, run:

    ```sh
    npm run test -w web
    npm run lint -w web
    npm run build -w web
    npm run prettier:check
    ```

- The build includes `tsc -b` and Vite bundling. Fix type, ESLint, Hooks, and compiler issues rather than broadly suppressing them. Scope any necessary exception narrowly and explain it.
- Run relevant Playwright tests for changed user flows and shared interactive components (`npm run test:e2e -- -g "<test name>"`). Inspect changed layouts at mobile/desktop widths; report checks actually run and any blockers.
- Documentation-only changes need formatting and reference review rather than the application test/build suite. Edit source, not generated `dist/` or `node_modules/`.
