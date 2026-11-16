import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'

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
 * Pick a channel through the custom listbox: open it, click the option
 * row whose text starts with the raw channel slug.
 */
async function selectChannel(page: Page, channel: string) {
    await page.getByLabel('Channel').click()
    await page
        .getByRole('option', { name: new RegExp(`^${channel}\\b`) })
        .click()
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
    await expect(page.getByText('reachable')).toBeVisible()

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
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()

    // If the feed was reachable, versions are listed; picking one that has
    // no tarball on disk must keep Save disabled while Download stays on.
    // The version picker is a custom listbox (chips need markup), so
    // interaction is click-based, not selectOption.
    const versionTrigger = page.getByRole('button', { name: 'Version' })
    if (await versionTrigger.isEnabled()) {
        await versionTrigger.click()
        const options = page.getByRole('option')
        if ((await options.count()) > 1) {
            await options.nth(1).click()
            await expect(
                page.getByRole('button', { name: 'Save' })
            ).toBeDisabled()
            await expect(
                page.getByRole('button', { name: 'Download' })
            ).toBeEnabled()
        }
    }
})
