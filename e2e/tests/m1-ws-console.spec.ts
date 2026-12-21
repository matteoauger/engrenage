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
    test('status chip follows the WS and the command form sends server input', async ({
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

        const command = page.getByRole('combobox', { name: 'Command' })

        // Plain text remains free-form input rather than opening command
        // autocomplete.
        await command.fill('Server restarting soon')
        await expect(page.getByRole('listbox')).toHaveCount(0)
        await command.press('Enter')
        await expect(page.locator('.xterm-rows')).toContainText(
            'ack: Server restarting soon',
            { timeout: 10_000 }
        )

        // Tab completes a command and then exposes its argument suggestions.
        await command.fill('/we')
        const weatherSuggestion = page.getByRole('option', {
            name: /\/weather/,
        })
        await expect(weatherSuggestion).toHaveAttribute(
            'aria-selected',
            'false'
        )
        await command.press('ArrowDown')
        await expect(weatherSuggestion).toHaveAttribute('aria-selected', 'true')
        await command.press('Tab')
        await expect(command).toHaveValue('/weather ')
        await expect(
            page.getByRole('option', { name: /setprecip, Weather action/ })
        ).toBeVisible()
        await command.press('Escape')
        await expect(
            page.getByRole('listbox', { name: 'Command suggestions' })
        ).toBeHidden()
        await expect(command).toHaveValue('/weather ')

        // Once suggestions are dismissed, arrows browse history and restore
        // the in-progress draft when moving past the newest entry.
        await command.press('ArrowUp')
        await expect(command).toHaveValue('Server restarting soon')
        await command.press('ArrowDown')
        await expect(command).toHaveValue('/weather ')

        // Enter submits the command and the terminal locally echoes it.
        await command.fill('echo-me')
        await command.press('Enter')
        await expect(page.locator('.xterm-rows')).toContainText(
            'ack: echo-me',
            {
                timeout: 10_000,
            }
        )
        await expect(command).toHaveValue('')

        // The send button uses the same path.
        await command.fill('hello')
        await page.getByRole('button', { name: 'Send' }).click()
        await expect(page.locator('.xterm-rows')).toContainText('ack: hello', {
            timeout: 10_000,
        })

        await command.focus()
        await command.press('ArrowUp')
        await expect(command).toHaveValue('hello')
        await command.press('ArrowUp')
        await expect(command).toHaveValue('echo-me')
        await command.press('ArrowUp')
        await expect(command).toHaveValue('Server restarting soon')
        await command.press('ArrowUp')
        await expect(command).toHaveValue('Server restarting soon')
        await command.press('ArrowDown')
        await expect(command).toHaveValue('echo-me')
        await command.press('ArrowDown')
        await expect(command).toHaveValue('hello')
        await command.press('ArrowDown')
        await expect(command).toHaveValue('')

        // Sending is disabled as soon as the console session stops.
        await page.request.post('/api/server/stop')
        await expect(command).toBeDisabled({ timeout: 10_000 })

        // Cleanup for later specs: leave the server stopped.
        await page.goto('/')
        await expect(page.getByText('stopped', { exact: true })).toBeVisible({
            timeout: 10_000,
        })
    })
})
