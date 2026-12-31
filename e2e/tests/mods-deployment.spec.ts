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

test('unconfirmed marketplace release requires confirmation before download', async ({
    page,
}) => {
    await page.setViewportSize({ width: 375, height: 800 })
    await login(page)
    let addRequested = false
    await page.route('**/api/versions', (route) =>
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
                revision: 0,
                mods: [],
                check: null,
            },
        })
    )
    await page.route('**/api/mods/deployment', (route) =>
        route.fulfill({
            json: {
                activeVersion: '1.22.7',
                liveState: 'clean',
                applied: null,
            },
        })
    )
    await page.route('**/api/mods/catalog?**', (route) =>
        route.fulfill({
            json: {
                versionSupported: true,
                nextOffset: null,
                items: [
                    {
                        modDbId: 12,
                        name: 'Unconfirmed fixture',
                        summary: '',
                        thumbnail: null,
                        side: 'both',
                        selectedRelease: {
                            releaseId: 50,
                            modId: 'fixture',
                            version: '1.0.0',
                            fileName: 'fixture.zip',
                            compatibleGameVersions: [],
                        },
                    },
                ],
            },
        })
    )
    await page.route('**/api/mods/versions/1.22.7/entries', async (route) => {
        addRequested = true
        await route.fulfill({
            status: 202,
            json: {
                id: 'unconfirmed-add',
                gameVersion: '1.22.7',
                state: 'queued',
                bytes: 0,
                error: null,
            },
        })
    })
    await page.route('**/api/mods/operations/unconfirmed-add', (route) =>
        route.fulfill({
            json: {
                id: 'unconfirmed-add',
                gameVersion: '1.22.7',
                state: 'done',
                bytes: 123,
                error: null,
            },
        })
    )

    await page.goto('/mods?version=1.22.7&tab=explore')
    await page
        .getByLabel('Only show releases compatible with this version')
        .uncheck()
    await page.getByRole('button', { name: 'Add', exact: true }).click()
    const warning = page.getByRole('dialog', {
        name: 'Install unconfirmed release?',
    })
    await expect(warning).toBeVisible()
    expect(addRequested).toBe(false)
    await warning.getByRole('button', { name: 'Cancel' }).click()
    await expect(warning).toBeHidden()
    expect(addRequested).toBe(false)

    await page.getByRole('button', { name: 'Add', exact: true }).click()
    await page
        .getByRole('dialog', { name: 'Install unconfirmed release?' })
        .getByRole('button', { name: 'Install unconfirmed release?' })
        .click()
    await expect.poll(() => addRequested).toBe(true)
})

test('My mods adopts supported live files and uploads a private mod', async ({
    page,
}) => {
    await page.setViewportSize({ width: 1280, height: 900 })
    await login(page)
    const liveMod = {
        modId: 'legacy',
        name: 'Legacy',
        version: '1.0.0',
        fileName: 'legacy.zip',
        sha256: 'legacy-hash',
        sizeBytes: 120,
    }
    const localMod = {
        ...liveMod,
        modId: 'privatepack',
        name: 'Private Pack',
        fileName: 'privatepack.zip',
        sha256: 'private-hash',
    }
    const manifest = (mods: (typeof localMod)[]) => ({
        schemaVersion: 1,
        gameVersion: '1.22.7',
        revision: mods.length,
        mods,
        check: null,
    })
    let activeManifest = manifest([])
    let liveState = 'unmanaged'
    let uploadStarted = false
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
        route.fulfill({ json: activeManifest })
    )
    await page.route('**/api/mods/deployment', (route) =>
        route.fulfill({
            json: {
                activeVersion: '1.22.7',
                liveState,
                applied: null,
            },
        })
    )
    await page.route('**/api/mods/deployment/adoption-preview', (route) =>
        route.fulfill({
            json: {
                activeVersion: '1.22.7',
                expectedTargetRevision: activeManifest.revision,
                liveFingerprint: 'fingerprint-1',
                liveMods: [liveMod],
                conflicts: [],
                unsupported: [],
                serverRunning: false,
            },
        })
    )
    await page.route('**/api/mods/deployment/adopt', async (route) => {
        const request = route.request().postDataJSON() as {
            liveFingerprint: string
            expectedTargetRevision: number
            decisions: unknown[]
        }
        expect(request.liveFingerprint).toBe('fingerprint-1')
        expect(request.expectedTargetRevision).toBe(0)
        expect(request.decisions).toEqual([])
        activeManifest = manifest([liveMod])
        liveState = 'clean'
        await route.fulfill({
            json: {
                manifest: activeManifest,
                archiveResult: {
                    processed: 1,
                    imported: 1,
                    skipped: 0,
                    failures: [],
                },
            },
        })
    })
    await page.route('**/api/mods/versions/1.22.7/upload', async (route) => {
        expect(route.request().headers()['content-type']).toContain(
            'multipart/form-data'
        )
        expect(
            route
                .request()
                .postData()
                ?.match(/filename=/g)?.length
        ).toBe(2)
        uploadStarted = true
        await route.fulfill({
            status: 202,
            json: {
                id: 'local-upload',
                gameVersion: '1.22.7',
                state: 'queued',
                bytes: 0,
                error: null,
            },
        })
    })
    await page.route('**/api/mods/operations/local-upload', (route) =>
        route.fulfill({
            json: {
                id: 'local-upload',
                gameVersion: '1.22.7',
                state: 'done',
                bytes: 120,
                error: null,
                archiveResult: {
                    processed: 2,
                    imported: 1,
                    skipped: 0,
                    failures: [
                        {
                            fileName: 'local-addon.zip',
                            modId: null,
                            reason: 'client_only',
                        },
                    ],
                },
            },
        })
    )

    await page.goto('/mods?version=1.22.7')
    await page.getByRole('button', { name: 'Review existing mods' }).click()
    await expect(page.getByText('legacy · 1.0.0 · legacy.zip')).toBeVisible()
    await page.getByRole('button', { name: 'Adopt live mods' }).click()
    await expect(
        page.getByText('1 imported · 0 kept staged · 0 failed')
    ).toBeVisible()
    await page.getByRole('dialog').getByText('Close', { exact: true }).click()

    await page.getByRole('button', { name: 'Upload mod' }).click()
    await page.getByLabel(/Mod ZIP/).setInputFiles([
        {
            name: 'privatepack.zip',
            mimeType: 'application/zip',
            buffer: Buffer.from('mock zip'),
        },
        {
            name: 'local-addon.zip',
            mimeType: 'application/zip',
            buffer: Buffer.from('mock addon'),
        },
    ])
    await page.getByRole('button', { name: 'Upload', exact: true }).click()
    await expect.poll(() => uploadStarted).toBe(true)
    await expect(
        page
            .getByRole('dialog', { name: 'Upload a local mod' })
            .getByText('1 imported · 0 kept staged · 1 failed')
    ).toBeVisible()
    await expect(
        page
            .getByRole('dialog', { name: 'Upload a local mod' })
            .getByText('Client-only mods cannot be installed on the server.')
    ).toBeVisible()
})
