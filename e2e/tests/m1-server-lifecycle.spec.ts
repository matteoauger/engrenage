import { execSync } from 'node:child_process'
import fs from 'node:fs'

import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'
const DATA_DIR = '/tmp/engrenage-e2e-data'
const VERSION = '1.22.7'

/**
 * M1 server lifecycle e2e suite — app-header server controls.
 *
 * The backend runs with the fake fixture (`[server] child_command` in the
 * webServer config), so start/stop/restart are real round-trips without the
 * game binary or a .NET runtime. Assertions stay on user-visible state:
 * the chip label and the button enabled-ness.
 *
 * Runs after m1-config alphabetically (single worker, shared DB), so the
 * reused-DB login path is expected.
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
 * Make a version assignable without touching the network: seed its
 * `game_versions` row through the sqlite3 CLI (available in the dev
 * environment) and create the runner folder. The folder only needs to
 * exist — the fixture is launched through `[server] child_command`, so no
 * real executable is required. WAL mode keeps the external write safe
 * against the running backend.
 */
function seedVersion(version: string) {
    const db = `${DATA_DIR}/engrenage.db`
    execSync(
        `sqlite3 '${db}' "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at) VALUES ('${version}', 'stable', 'manual', 0);"`
    )
    fs.mkdirSync(`${DATA_DIR}/runners/${version}`, { recursive: true })
}

test.describe('server lifecycle', () => {
    test('start is refused without an assigned version', async ({ page }) => {
        await loginAsAdmin(page)
        await page.goto('/')

        // Unassigned: the state is stopped, so Start is enabled, and the
        // backend refusal surfaces as a localized error toast.
        const start = page.getByRole('button', { name: 'Start', exact: true })
        await expect(start).toBeEnabled()
        await start.click()

        await expect(page.getByText('Server action failed')).toBeVisible()
        await expect(
            page.getByText('No version is assigned to the server')
        ).toBeVisible()
    })

    test('start shows a localized error when the server port is occupied', async ({
        page,
    }) => {
        await loginAsAdmin(page)
        await page.route('**/api/server/start', async (route) => {
            await route.fulfill({
                status: 409,
                contentType: 'application/json',
                body: JSON.stringify({
                    code: 'server_port_in_use',
                    error: 'configured server port is already in use',
                }),
            })
        })

        await page
            .locator('header')
            .getByRole('button', { name: 'Start', exact: true })
            .click()

        await expect(page.getByText('Server action failed')).toBeVisible()
        await expect(
            page.getByText(
                'The configured server port is already in use. Stop the other process or change the port in Configuration.'
            )
        ).toBeVisible()
    })

    test('start, restart and stop cycle through the chip', async ({ page }) => {
        await loginAsAdmin(page)
        seedVersion(VERSION)

        // The assign route is GET/PUT (a POST is 405).
        const assign = await page.request.put('/api/server/version', {
            data: { version: VERSION },
        })
        const assignBody = await assign.text()
        expect(assign.status(), assignBody).toBe(200)

        await page.goto('/')
        await expect(page.getByText(`version ${VERSION}`)).toBeVisible()

        await page.getByRole('button', { name: 'Start', exact: true }).click()
        await expect(page.getByText('running', { exact: true })).toBeVisible({
            timeout: 10_000,
        })
        await expect(page.getByText(/up for/)).toBeVisible()

        // Restart goes through its confirmation dialog.
        await page
            .locator('header')
            .getByRole('button', { name: 'Restart', exact: true })
            .click()
        await page
            .getByRole('dialog')
            .getByRole('button', { name: 'Restart', exact: true })
            .click()
        await expect(page.getByText('running', { exact: true })).toBeVisible({
            timeout: 10_000,
        })

        await page
            .locator('header')
            .getByRole('button', { name: 'Stop', exact: true })
            .click()
        await page
            .getByRole('dialog')
            .getByRole('button', { name: 'Stop', exact: true })
            .click()
        await expect(page.getByText('stopped', { exact: true })).toBeVisible({
            timeout: 10_000,
        })
    })
})
