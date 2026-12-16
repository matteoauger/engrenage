import fs from 'node:fs'

import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'
const DATA_DIR = '/tmp/engrenage-e2e-data'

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

        const restore = await page.request.post('/api/auth/change-password', {
            data: {
                currentPassword: NEW_PASSWORD,
                newPassword: BOOTSTRAP_PASSWORD,
            },
        })
        expect(restore.status()).toBe(200)
    }
}

test('logs page searches parsed game files and excludes console capture', async ({
    page,
}) => {
    await loginAsAdmin(page)
    await page.setViewportSize({ width: 375, height: 812 })
    const logsDir = `${DATA_DIR}/server_data/Logs`
    fs.mkdirSync(logsDir, { recursive: true })
    const logLines = Array.from({ length: 105 }, (_, index) => {
        const totalSeconds = 34 + index
        const minute = 53 + Math.floor(totalSeconds / 60)
        const second = String(totalSeconds % 60).padStart(2, '0')
        const message =
            index === 0 ? 'World initialized' : `Maintenance cycle ${index}`
        const source = index % 2 === 0 ? 'Server Notification' : 'Server Event'
        return `7.3.2025 19:${minute}:${second} [${source}] ${message}`
    })
    fs.writeFileSync(`${logsDir}/server-main.log`, `${logLines.join('\n')}\n`)
    fs.writeFileSync(
        `${logsDir}/manager-console.out`,
        '7.3.2025 19:53:36 [Server Error] console capture stays separate\n'
    )

    await page.goto('/logs')
    await expect(
        page.getByRole('heading', { name: 'Server logs' })
    ).toBeVisible()
    await expect(page.getByLabel('Log file')).toHaveCount(0)
    const from = await page.getByLabel('From').boundingBox()
    const to = await page.getByLabel('To').boundingBox()
    expect(from).not.toBeNull()
    expect(to).not.toBeNull()
    expect(Math.abs((from?.y ?? 0) - (to?.y ?? 0))).toBeLessThan(2)

    await page.getByLabel('Search text').fill('World initialized')
    await expect(
        page.getByRole('button', { name: 'World initialized' })
    ).toBeVisible()
    const entries = page.getByRole('region', { name: 'Entries' })
    await expect(entries.getByText('Server Notification')).toBeVisible()
    await expect(page.getByText('manager-console.out')).toHaveCount(0)
    let logRequests = 0
    page.on('request', (request) => {
        if (
            request.url().includes('/api/logs/entries') ||
            request.url().includes('/api/logs/files')
        ) {
            logRequests += 1
        }
    })
    await page.waitForTimeout(3500)
    expect(logRequests).toBe(0)
    await page.getByRole('button', { name: 'Refresh logs' }).click()
    await expect.poll(() => logRequests).toBe(2)

    const worldRow = entries.getByRole('row').filter({
        hasText: 'World initialized',
    })
    await worldRow.getByRole('cell').first().click()
    await expect(page.getByText(/7\.3\.2025 19:53:34/)).toBeVisible()

    await page.getByLabel('Search text').fill('')
    await expect(page.getByText('25 loaded')).toBeVisible()
    await expect(page.getByLabel('Entries per page')).toHaveValue('25')
    await page.getByLabel('Source').selectOption('Server Event')
    await expect(entries.getByText('Server Event').first()).toBeVisible()
    await expect(entries.getByText('Server Notification')).toHaveCount(0)
    await page.getByRole('button', { name: 'Clear filters' }).click()
    await expect(page.getByLabel('Source')).toHaveValue('')
    await expect(page.getByLabel('Severity')).toHaveValue('')
    await expect(entries.getByText('Server Notification').first()).toBeVisible()
    await expect(page.getByText('25 loaded')).toBeVisible()
    await page.getByLabel('Entries per page').selectOption('50')
    await expect(page.getByText('50 loaded')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Older' })).toBeEnabled()
    await page.getByRole('button', { name: 'Older' }).click()
    await expect(page.getByText('50 loaded')).toBeVisible()
    await expect(page.getByText('Page 2')).toBeVisible()
    await page.getByRole('button', { name: 'Newer' }).click()
    await expect(page.getByText('50 loaded')).toBeVisible()
})

test('server settings expose preset log retention choices', async ({
    page,
}) => {
    await loginAsAdmin(page)
    await page.goto('/config')

    const retention = page.getByLabel('History retention (months)')
    await expect(retention).toHaveValue('6')
    await expect(retention.locator('option')).toHaveCount(5)
    await retention.selectOption('24')

    const settingsPanel = page.locator('div.rounded-lg').filter({
        has: page.getByRole('heading', {
            name: 'Vintage Story server settings',
        }),
    })
    await settingsPanel.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Settings saved.')).toBeVisible()

    const settings = await page.request.get('/api/settings')
    const settingsBody = await settings.json()
    expect(settingsBody).toMatchObject({ logRetentionMonths: 24 })
    expect(settingsBody).not.toHaveProperty('persistentLogs')

    // Keep later shared-database suites independent of this setting.
    const restore = await page.request.patch('/api/settings', {
        data: {
            logRetentionMonths: 6,
        },
    })
    expect(restore.status()).toBe(200)
})
