import { expect, test, type Page } from '@playwright/test'

const PASSWORD = 'engrenage-e2e-password'

async function login(page: Page) {
    await page.goto('/')
    await page.getByLabel('Username').fill('admin')
    await page.getByLabel('Password').fill(PASSWORD)
    await page.getByRole('button', { name: 'Sign in' }).click()
    await expect(
        page.getByText(/Change your password|Server status and activity/)
    ).toBeVisible()
    if (await page.getByText('Change your password').isVisible()) {
        await page.getByLabel('Current password').fill(PASSWORD)
        await page
            .getByLabel('New password', { exact: true })
            .fill('changed-password-1')
        await page.getByLabel('Confirm new password').fill('changed-password-1')
        await page.getByRole('button', { name: 'Save new password' }).click()
        await expect(
            page.getByRole('heading', { name: 'Game server' })
        ).toBeVisible()
        const restore = await page.request.post('/api/auth/change-password', {
            data: {
                currentPassword: 'changed-password-1',
                newPassword: PASSWORD,
            },
        })
        expect(restore.status()).toBe(200)
    }
}

for (const width of [375, 1280]) {
    test(`mod deployment review applies without checkboxes at ${width}px (mocked API)`, async ({
        page,
    }) => {
        await page.setViewportSize({ width, height: 800 })
        await login(page)
        let applied = false
        let confirmed = false
        const entry = {
            modId: 'fixture',
            name: 'Fixture',
            source: 'moddb',
            modDbId: 12,
            releaseId: 44,
            version: '1.0.0',
            fileName: 'fixture.zip',
            sha256: 'abc123',
            sizeBytes: 123,
            side: 'both',
            dependencies: {},
            compatibleGameVersions: ['1.22.7'],
        }
        await page.route('**/api/versions*', (route) =>
            route.fulfill({
                json: {
                    versions: [
                        {
                            name: '1.22.7',
                            channel: 'stable',
                            source: 'manual',
                            discoveredAt: 0,
                            install: { folderPresent: true, state: 'done' },
                        },
                    ],
                },
            })
        )
        await page.route('**/api/server/version', (route) =>
            route.fulfill({ json: { version: '1.22.7' } })
        )
        await page.route('**/api/mods/versions/1.22.7', (route) =>
            route.fulfill({
                json: {
                    schemaVersion: 1,
                    gameVersion: '1.22.7',
                    revision: 1,
                    mods: [entry],
                    check: null,
                },
            })
        )
        await page.route('**/api/mods/deployment', (route) =>
            route.fulfill({
                json: {
                    activeVersion: '1.22.7',
                    liveState: 'clean',
                    applied: {
                        schemaVersion: 1,
                        gameVersion: '1.22.7',
                        revision: applied ? 1 : 0,
                        mods: applied ? [entry] : [],
                        operationId: 'earlier',
                        appliedAt: 0,
                    },
                },
            })
        )
        await page.route('**/api/mods/deployment/preview', (route) =>
            route.fulfill({
                json: {
                    targetVersion: '1.22.7',
                    expectedRevision: 1,
                    token: 'exact-review',
                    added: [entry],
                    updated: [],
                    removed: [],
                    blockers: [],
                    unknown: ['fixture:abc123'],
                    warnings: [],
                    serverRunning: false,
                },
            })
        )
        await page.route('**/api/mods/deployment/apply', async (route) => {
            const body = route.request().postDataJSON() as {
                previewToken: string
                targetVersion: string
            }
            confirmed =
                body.previewToken === 'exact-review' &&
                body.targetVersion === '1.22.7' &&
                !('acknowledgements' in body)
            applied = true
            await route.fulfill({
                status: 202,
                json: {
                    id: 'mod-apply',
                    gameVersion: '1.22.7',
                    state: 'queued',
                    bytes: 0,
                    error: null,
                },
            })
        })
        await page.route('**/api/mods/operations/mod-apply', (route) =>
            route.fulfill({
                json: {
                    id: 'mod-apply',
                    gameVersion: '1.22.7',
                    state: 'done',
                    bytes: 123,
                    error: null,
                },
            })
        )

        await page.goto('/mods?version=1.22.7')
        const review = page.getByRole('button', { name: 'Review & apply' })
        await expect(review).toBeVisible()
        await review.click()
        const dialog = page.getByRole('dialog', {
            name: 'Review mod deployment',
        })
        await expect(dialog).toBeVisible()
        await expect(
            dialog.getByText('Compatibility for fixture is unknown.')
        ).toBeVisible()
        await expect(dialog.getByRole('checkbox')).toHaveCount(0)
        await expect(
            dialog.getByRole('button', { name: 'Apply changes' })
        ).toBeEnabled()
        await page.keyboard.press('Escape')
        await expect(dialog).toBeHidden()
        await expect(review).toBeFocused()

        await review.click()
        await dialog.getByRole('button', { name: 'Apply changes' }).click()
        await expect(
            page.getByText('Mods applied. The server remains stopped.')
        ).toBeVisible()
        expect(confirmed).toBe(true)
        const overflow = await page.evaluate(
            () => document.documentElement.scrollWidth > window.innerWidth
        )
        expect(overflow).toBe(false)
    })
}
