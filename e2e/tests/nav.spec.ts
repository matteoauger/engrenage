import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'

/**
 * Mobile-nav e2e suite — the responsive shell at phone width.
 *
 * Below `lg` the sidebar is an off-canvas drawer behind a hamburger button;
 * these tests pin that behavior (closed by default, opens on the button,
 * navigation closes it). The 375×812 viewport matches the smallest layout
 * the drawer targets; the login helper mirrors m1-config.spec.ts exactly
 * (including restoring the bootstrap password) so the DB invariants hold
 * no matter where this file lands in the alphabetical run order.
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

test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 812 })
})

test('sidebar is a closed drawer on phone width', async ({ page }) => {
    await loginAsAdmin(page)

    // Drawer hidden behind the hamburger: the sidebar links are not
    // interactable until the button opens it.
    const hamburger = page.getByRole('button', {
        name: 'Open navigation menu',
    })
    await expect(hamburger).toBeVisible()
    await expect(hamburger).toHaveAttribute('aria-expanded', 'false')
    await expect(page.getByRole('link', { name: 'Dashboard' })).toBeHidden()

    await hamburger.click()
    await expect(page.getByRole('link', { name: 'Dashboard' })).toBeVisible()
    await expect(hamburger).toHaveAttribute('aria-expanded', 'true')
})

test('drawer navigation closes the drawer', async ({ page }) => {
    await loginAsAdmin(page)

    await page.getByRole('button', { name: 'Open navigation menu' }).click()
    await page.getByRole('link', { name: 'Configuration' }).click()

    await expect(
        page.getByRole('heading', { name: 'Server version' })
    ).toBeVisible()
    // The drawer is gone again (link not interactable, hamburger reset).
    await expect(page.getByRole('link', { name: 'Configuration' })).toBeHidden()
    await expect(
        page.getByRole('button', { name: 'Open navigation menu' })
    ).toHaveAttribute('aria-expanded', 'false')
})

test('server controls stay in the header across app pages on phone width', async ({
    page,
}) => {
    await loginAsAdmin(page)

    for (const path of ['/', '/config', '/console', '/unknown-page']) {
        await page.goto(path)
        const header = page.locator('header')
        await expect(
            header.getByRole('button', { name: 'Start', exact: true })
        ).toBeVisible()
        await expect(
            header.getByRole('button', { name: 'Restart', exact: true })
        ).toBeVisible()
        await expect(
            header.getByRole('button', { name: 'Stop', exact: true })
        ).toBeVisible()

        const { viewportWidth, documentWidth } = await page.evaluate(() => ({
            viewportWidth: document.documentElement.clientWidth,
            documentWidth: document.documentElement.scrollWidth,
        }))
        expect(documentWidth).toBeLessThanOrEqual(viewportWidth)
    }
    await expect(
        page.getByRole('heading', { name: 'Page not found' })
    ).toBeVisible()
})

test('server controls are absent from the standalone login page', async ({
    page,
}) => {
    await page.goto('/login')

    await expect(page.getByLabel('Username')).toBeVisible()
    await expect(page.locator('header')).toHaveCount(0)
    await expect(
        page.getByRole('button', { name: 'Start', exact: true })
    ).toHaveCount(0)
})
