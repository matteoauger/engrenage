import { execSync } from 'node:child_process'
import fs from 'node:fs'

import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'
const DATA_DIR = '/tmp/engrenage-e2e-data'
const SERVER_PORT = 43243
const VERSION = '1.22.7'
const NEXT_VERSION = '1.22.8'

/**
 * M1 config e2e suite — server version panel.
 *
 * Deliberately feed-independent: no downloads are started (the suite must
 * stay fast and offline-safe). It covers the panel skeleton: channel badge,
 * the experimental warning, the linked version dropdown and the Save gate.
 *
 * Login helper handles both DB states (fresh → forced password change,
 * reused → straight to the app), mirroring m0.spec.ts, and restores the
 * bootstrap password so the suites stay repeatable. With the single
 * Playwright worker (see playwright.config.ts) this file always runs after
 * m0, so the reused-DB branch is the expected path.
 */
async function loginAsAdmin(page: Page) {
    await page.goto('/')
    await page.getByLabel('Username').fill('admin')
    await page.getByLabel('Password').fill(BOOTSTRAP_PASSWORD)
    await page.getByRole('button', { name: 'Sign in' }).click()
    await expect(
        page.getByText(/Change your password|Server status and activity/)
    ).toBeVisible()

    if (await page.getByText('Change your password').isVisible()) {
        await page.getByLabel('Current password').fill(BOOTSTRAP_PASSWORD)
        await page
            .getByLabel('New password', { exact: true })
            .fill(NEW_PASSWORD)
        await page.getByLabel('Confirm new password').fill(NEW_PASSWORD)
        await page.getByRole('button', { name: 'Save new password' }).click()
        await expect(
            page.getByRole('heading', { name: 'Game server', level: 2 })
        ).toBeVisible()

        // Restore the bootstrap password (cookies are shared with
        // page.request), keeping the suite repeatable.
        const restore = await page.request.post('/api/auth/change-password', {
            data: {
                currentPassword: NEW_PASSWORD,
                newPassword: BOOTSTRAP_PASSWORD,
            },
        })
        expect(restore.status()).toBe(200)
    }
}

/**
 * Pick a channel through the custom listbox: open it, click the option
 * row whose text starts with the raw channel slug.
 */
async function selectChannel(page: Page, channel: string) {
    await page.getByLabel('Channel').click()
    await page
        .getByRole('option', { name: new RegExp(`^${channel}\\b`) })
        .click()
}

/**
 * Make a version assignable without touching the network: seed its
 * `game_versions` row through the sqlite3 CLI (available in the dev
 * environment) and create the runner folder. Mirrors the helper in
 * m1-server-lifecycle.spec.ts.
 */
function seedVersion(version: string) {
    const db = `${DATA_DIR}/engrenage.db`
    execSync(
        `sqlite3 '${db}' "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at) VALUES ('${version}', 'stable', 'manual', 0);"`
    )
    execSync(
        `sqlite3 '${db}' "INSERT OR IGNORE INTO installations (version, state, started_at, finished_at, bytes) VALUES ('${version}', 'done', 0, 0, 0);"`
    )
    fs.mkdirSync(`${DATA_DIR}/runners/${version}`, { recursive: true })
}

/**
 * The settings panel card: anchored on its heading. Several panels have
 * Save buttons, so every panel-scoped assertion must pick its card first.
 */
function settingsPanel(page: Page) {
    return page.locator('div.rounded-lg').filter({
        has: page.getByRole('heading', {
            name: 'Vintage Story server settings',
        }),
    })
}

/**
 * The version panel card: anchored on its heading, like `settingsPanel`.
 */
function versionPanel(page: Page) {
    return page
        .locator('div.rounded-lg')
        .filter({ has: page.getByRole('heading', { name: 'Server version' }) })
}

/**
 * Wait for the lifecycle state to reach `state` on the status WebSocket
 * (the only status source — there is no HTTP status route). The watch
 * runs inside the page so the session cookie rides the upgrade; each
 * attempt opens a fresh connection and resolves on the first matching
 * frame (the snapshot), so an already-reached state returns instantly.
 */
async function waitForServerState(page: Page, state: string) {
    await expect
        .poll(
            () =>
                page.evaluate((target) => {
                    return new Promise<string>((resolve, reject) => {
                        const ws = new WebSocket(
                            `ws://${location.host}/api/server/ws/status`
                        )
                        const bail = () => {
                            clearTimeout(timer)
                            ws.close()
                            reject(new Error('status ws timeout'))
                        }
                        const timer = setTimeout(bail, 5_000)
                        ws.onmessage = (event) => {
                            const data = JSON.parse(event.data as string) as {
                                state?: string
                            }
                            if (data.state === target) {
                                clearTimeout(timer)
                                ws.close()
                                resolve(data.state)
                            }
                        }
                        ws.onerror = bail
                    })
                }, state),
            { timeout: 10_000 }
        )
        .toBe(state)
}

test('config page shows the server version panel', async ({ page }) => {
    await loginAsAdmin(page)
    await page.goto('/config')

    await expect(
        page.getByRole('heading', { name: 'Server version' })
    ).toBeVisible()
    // Raw channel slugs (never localized) with the release-stage chip.
    await expect(page.getByLabel('Channel')).toContainText('stable')
    await expect(page.getByText('Recommended', { exact: true })).toBeVisible()
    // Stable channel: no experimental warning.
    await expect(
        page.getByText('Experimental versions may contain bugs')
    ).toHaveCount(0)
    // Nothing assigned yet: the save hint says so.
    await expect(
        page.getByText('No server version installed yet.')
    ).toBeVisible()

    // Housekeeping: nothing downloaded on a fresh instance.
    await expect(
        page.getByRole('heading', { name: 'Housekeeping' })
    ).toBeVisible()
    await expect(
        page.getByText('Nothing to clean up — no downloaded versions on disk.')
    ).toBeVisible()
})

test('settings query errors are visible and can be retried', async ({
    page,
}) => {
    await loginAsAdmin(page)

    let failSettings = true
    await page.route('**/api/settings', async (route) => {
        if (route.request().method() !== 'GET' || !failSettings) {
            await route.continue()
            return
        }
        await route.fulfill({
            status: 503,
            contentType: 'application/json',
            body: JSON.stringify({ error: 'temporarily unavailable' }),
        })
    })

    await page.goto('/config')
    const panel = settingsPanel(page)
    await expect(panel.getByRole('alert')).toHaveText(
        'Could not load this data.',
        { timeout: 15_000 }
    )
    failSettings = false
    await panel.getByRole('button', { name: 'retry' }).click()
    await expect(page.getByLabel('Port', { exact: true })).toBeEnabled()
})

test('version list keeps keyboard selection valid when polled options shrink', async ({
    page,
}) => {
    await loginAsAdmin(page)

    let shrinkOptions = false
    const versions = [
        {
            name: '1.22.9',
            channel: 'stable',
            source: 'manual',
            discoveredAt: 0,
        },
        {
            name: '1.22.8',
            channel: 'stable',
            source: 'manual',
            discoveredAt: 0,
        },
        {
            name: '1.22.7',
            channel: 'stable',
            source: 'manual',
            discoveredAt: 0,
            download: {
                state: 'running',
                bytes: 1,
                sha256: null,
                error: null,
                startedAt: 1,
                finishedAt: null,
                filePresent: false,
            },
        },
    ]

    await page.route('**/api/versions', async (route) => {
        if (route.request().method() !== 'GET') {
            await route.continue()
            return
        }
        await route.fulfill({
            contentType: 'application/json',
            body: JSON.stringify({
                versions: shrinkOptions ? versions.slice(0, 2) : versions,
            }),
        })
    })

    await page.goto('/config')
    const trigger = page.getByRole('button', { name: 'Version' })
    const versionOptions = page.getByRole('listbox').getByRole('option')
    await expect(trigger).toContainText('1.22.9')
    await trigger.click()
    await expect(versionOptions).toHaveCount(3)
    await trigger.press('End')
    shrinkOptions = true

    await expect(versionOptions).toHaveCount(2)
    await expect(trigger).toHaveAttribute(
        'aria-activedescendant',
        'version-select-option-1.22.8'
    )
    await trigger.press('Enter')
    await expect(trigger).toContainText('1.22.8')
})

test('selecting an experimental channel shows the warning', async ({
    page,
}) => {
    await loginAsAdmin(page)
    await page.goto('/config')

    await selectChannel(page, 'unstable')
    await expect(
        page.getByText('Experimental versions may contain bugs')
    ).toBeVisible()
    await expect(page.getByText('Experimental', { exact: true })).toBeVisible()
    await expect(page.getByText('Recommended', { exact: true })).toHaveCount(0)

    // Back to stable: warning gone, chip flips back.
    await selectChannel(page, 'stable')
    await expect(
        page.getByText('Experimental versions may contain bugs')
    ).toHaveCount(0)
    await expect(page.getByText('Recommended', { exact: true })).toBeVisible()
})

test('client-side navigation back to config does not crash', async ({
    page,
}) => {
    await loginAsAdmin(page)

    // First visit warms the react-query cache; leaving and returning via
    // the sidebar mounts the panel with cached query data. React Query
    // then evaluates refetchInterval during the useQuery call — a TDZ
    // regression (ref declared after useQuery) crashed exactly here.
    await page.goto('/config')
    await expect(
        page.getByRole('heading', { name: 'Server version' })
    ).toBeVisible()

    await page.getByRole('link', { name: 'Dashboard' }).click()
    await expect(
        page.getByRole('heading', { name: 'Game server', level: 2 })
    ).toBeVisible()

    await page.getByRole('link', { name: 'Configuration' }).click()
    await expect(
        page.getByRole('heading', { name: 'Server version' })
    ).toBeVisible()
    await expect(page.getByLabel('Channel')).toContainText('stable')
})

test('save stays disabled until a version is downloaded', async ({ page }) => {
    await loginAsAdmin(page)
    await page.goto('/config')

    // Nothing selected (or nothing downloaded): Save must refuse.
    await expect(
        versionPanel(page).getByRole('button', { name: 'Save' })
    ).toBeDisabled()

    // If the feed was reachable, versions are listed; picking one that has
    // no tarball on disk must keep Save disabled while Download stays on.
    // The version picker is a custom listbox (chips need markup), so
    // interaction is click-based, not selectOption.
    const versionTrigger = page.getByRole('button', { name: 'Version' })
    if (await versionTrigger.isEnabled()) {
        await versionTrigger.click()
        const options = page.getByRole('listbox').getByRole('option')
        if ((await options.count()) > 1) {
            await options.nth(1).click()
            await expect(
                versionPanel(page).getByRole('button', { name: 'Save' })
            ).toBeDisabled()
            await expect(
                page.getByRole('button', { name: 'Download' })
            ).toBeEnabled()
        }
    }
})

test('settings panel edits autostart and the port', async ({ page }) => {
    await loginAsAdmin(page)
    await page.goto('/config')

    const port = page.getByLabel('Port', { exact: true })
    await expect(port).toBeEnabled()
    await expect(port).toHaveValue(String(SERVER_PORT))

    const currentSettings = async () =>
        (await (await page.request.get('/api/settings')).json()) as {
            autostartGameserver: boolean
            serverPort: number
        }

    // Flipping the toggle only stages a draft: nothing is persisted
    // until Save.
    await page.getByRole('switch', { name: 'Autostart' }).click()
    await expect(
        settingsPanel(page).getByRole('button', { name: 'Save' })
    ).toBeEnabled()
    expect((await currentSettings()).autostartGameserver).toBe(false)

    // One Save applies both drafts together.
    await port.fill(String(SERVER_PORT + 1))
    await settingsPanel(page).getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Settings saved.')).toBeVisible()
    await expect
        .poll(async () => (await currentSettings()).autostartGameserver)
        .toBe(true)
    await expect
        .poll(async () => (await currentSettings()).serverPort)
        .toBe(SERVER_PORT + 1)

    // Restore for the suites that follow (single worker, shared state).
    const reset = await page.request.patch('/api/settings', {
        data: { autostartGameserver: false, serverPort: SERVER_PORT },
    })
    expect(reset.status()).toBe(200)
})

test('saving a port while the server runs offers a restart', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)

    // Bring the fake server up through the API: the dialog flow needs a
    // running server, which only exists with an assigned version.
    const assign = await page.request.put('/api/server/version', {
        data: { version: VERSION },
    })
    expect(assign.status()).toBe(200)
    const start = await page.request.post('/api/server/start')
    expect(start.status()).toBe(200)
    await waitForServerState(page, 'running')

    await page.goto('/config')
    const port = page.getByLabel('Port', { exact: true })
    await expect(port).toHaveValue(String(SERVER_PORT))
    await port.fill(String(SERVER_PORT + 1))
    await settingsPanel(page).getByRole('button', { name: 'Save' }).click()

    // The running server keeps the old port until a fresh process; the
    // panel offers the restart through its confirmation dialog.
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByText('Restart needed')).toBeVisible()
    await dialog.getByRole('button', { name: 'Restart now' }).click()
    await expect(
        page.getByText('The server is restarting to apply the new settings.')
    ).toBeVisible()
    await waitForServerState(page, 'running')

    // Restore: stop, reset the port, unassign the version so
    // m1-server-lifecycle starts from an unassigned stopped instance.
    const stop = await page.request.post('/api/server/stop')
    expect(stop.status()).toBe(200)
    await waitForServerState(page, 'stopped')

    const reset = await page.request.patch('/api/settings', {
        data: { autostartGameserver: false, serverPort: SERVER_PORT },
    })
    expect(reset.status()).toBe(200)
    execSync(
        `sqlite3 '${DATA_DIR}/engrenage.db' "DELETE FROM server_settings;"`
    )
})

test('changing the runner while the server runs confirms before restarting', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)
    seedVersion(NEXT_VERSION)

    const assign = await page.request.put('/api/server/version', {
        data: { version: VERSION },
    })
    expect(assign.status()).toBe(200)
    const start = await page.request.post('/api/server/start')
    expect(start.status()).toBe(200)
    await waitForServerState(page, 'running')

    await page.goto('/config')
    const versionSelect = page.getByRole('button', { name: 'Version' })
    await versionSelect.click()
    await page.getByRole('option', { name: new RegExp(NEXT_VERSION) }).click()
    const save = versionPanel(page).getByRole('button', { name: 'Save' })

    await save.click()
    const restartDialog = page.getByRole('dialog')
    await expect(restartDialog).toContainText(
        'This action requires a server restart.'
    )
    await restartDialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(page.getByRole('dialog')).toHaveCount(0)
    await expect(versionSelect).toContainText(NEXT_VERSION)

    const unchanged = await (
        await page.request.get('/api/server/version')
    ).json()
    expect(unchanged.version).toBe(VERSION)
    await waitForServerState(page, 'running')

    await save.click()
    await page
        .getByRole('dialog')
        .getByRole('button', { name: 'Restart', exact: true })
        .click()

    await expect(
        page.getByText(`Server version set to ${NEXT_VERSION}.`)
    ).toBeVisible()
    await expect
        .poll(async () => {
            const response = await page.request.get('/api/server/version')
            return ((await response.json()) as { version: string }).version
        })
        .toBe(NEXT_VERSION)
    await waitForServerState(page, 'running')

    const stop = await page.request.post('/api/server/stop')
    expect(stop.status()).toBe(200)
    await waitForServerState(page, 'stopped')
    execSync(
        `sqlite3 '${DATA_DIR}/engrenage.db' "DELETE FROM server_settings;"`
    )
})
