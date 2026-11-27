import { execSync } from 'node:child_process'
import fs from 'node:fs'

import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'
const DATA_DIR = '/tmp/engrenage-e2e-data'
const VERSION = '1.22.7'

/**
 * M1 console e2e suite — WebSocket status push and the xterm console.
 *
 * The backend runs with the fake fixture (`[server] child_command` in the
 * webServer config), which echoes every stdin line as `ack: <line>` and
 * prints known startup lines, so console round-trips are asserted without
 * the game binary.
 *
 * Runs after m1-server-lifecycle alphabetically (single worker, shared
 * DB): the version is assignable and the lifecycle suite's precondition
 * (nothing assigned yet) is not disturbed. Login helper mirrors the other
 * suites, handling both DB states and restoring the bootstrap password.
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
        await expect(page.getByText('reachable')).toBeVisible()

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
 * Same seeding helper as the other suites: make the version assignable
 * without touching the network (sqlite3 CLI + an empty runner folder —
 * the fixture needs no real executable).
 */
function seedVersion(version: string) {
    const db = `${DATA_DIR}/engrenage.db`
    execSync(
        `sqlite3 '${db}' "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at) VALUES ('${version}', 'stable', 'manual', 0);"`
    )
    fs.mkdirSync(`${DATA_DIR}/runners/${version}`, { recursive: true })
}

test.describe('console', () => {
    test('status chip follows the WS and the console echoes typed commands', async ({
        page,
    }) => {
        await loginAsAdmin(page)
        seedVersion(VERSION)

        // Assignable version + stopped baseline (idempotent either way).
        const assign = await page.request.put('/api/server/version', {
            data: { version: VERSION },
        })
        expect(assign.status(), await assign.text()).toBe(200)
        await page.request.post('/api/server/stop')

        await page.goto('/')
        await expect(page.getByText('stopped', { exact: true })).toBeVisible({
            timeout: 10_000,
        })

        // Start via the API: the dashboard chip must flip to running on
        // the status WebSocket, without any reload.
        const start = await page.request.post('/api/server/start')
        expect(start.status(), await start.text()).toBe(200)
        await expect(page.getByText('running', { exact: true })).toBeVisible({
            timeout: 10_000,
        })

        // The console's history replay carries the fixture's startup
        // lines (sent right after the session announcement).
        await page.getByRole('link', { name: 'Console' }).click()
        await expect(page.locator('.xterm-rows')).toContainText(
            'Vintage Story Server',
            { timeout: 10_000 }
        )

        // Typed input reaches the server's stdin and comes back echoed.
        await page.locator('.xterm').click()
        await page.keyboard.type('echo-me')
        await page.keyboard.press('Enter')
        await expect(page.locator('.xterm-rows')).toContainText(
            'ack: echo-me',
            {
                timeout: 10_000,
            }
        )

        // Line editing is local: backspaces erase before Enter, so the
        // server never sees the deleted characters ('hello!' − 2 → hell).
        await page.keyboard.type('hello!')
        await page.keyboard.press('Backspace')
        await page.keyboard.press('Backspace')
        await page.keyboard.press('Enter')
        await expect(page.locator('.xterm-rows')).toContainText('ack: hell', {
            timeout: 10_000,
        })

        // Cleanup for later specs: leave the server stopped.
        await page.request.post('/api/server/stop')
        await page.goto('/')
        await expect(page.getByText('stopped', { exact: true })).toBeVisible({
            timeout: 10_000,
        })
    })
})
