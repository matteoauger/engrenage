import { execSync } from 'node:child_process'
import fs from 'node:fs'

import { expect, test, type Page } from '@playwright/test'

const BOOTSTRAP_PASSWORD = 'engrenage-e2e-password'
const NEW_PASSWORD = 'changed-password-1'
const DATA_DIR = '/tmp/engrenage-e2e-data'
const VERSION = '1.22.7'

function seedVersion(version: string) {
    const db = `${DATA_DIR}/engrenage.db`
    execSync(
        `sqlite3 '${db}' "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at) VALUES ('${version}', 'stable', 'manual', 0);"`
    )
    execSync(
        `sqlite3 '${db}' "INSERT OR REPLACE INTO installations (version, state, started_at, finished_at) VALUES ('${version}', 'done', 0, 0);"`
    )
    fs.mkdirSync(`${DATA_DIR}/runners/${version}`, { recursive: true })
}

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

test('players page searches, sorts and refreshes the roster', async ({
    page,
}) => {
    await loginAsAdmin(page)

    let playerRequests = 0
    await page.route('**/api/players', async (route) => {
        if (route.request().method() !== 'GET') {
            await route.continue()
            return
        }
        playerRequests++
        await route.fulfill({
            contentType: 'application/json',
            body: JSON.stringify({
                whitelistEnabled: true,
                players: [
                    {
                        playerId: 'uid-z',
                        name: 'Zelda',
                        roleCode: 'suplayer',
                        firstJoined: null,
                        lastJoined: '11/30/2026 8:43 PM',
                        onlineStatus: 'online',
                        whitelistStatus: 'listed',
                        whitelistEntry: {
                            playerName: 'Zelda',
                            untilDate: null,
                            reason: null,
                            issuedByPlayerName: 'Console',
                        },
                        banStatus: 'not_listed',
                        banEntry: null,
                    },
                    {
                        playerId: 'uid-a',
                        name: 'Ada',
                        roleCode: 'admin',
                        firstJoined: '11/28/2026 5:00 PM',
                        lastJoined: '11/30/2026 8:00 PM',
                        onlineStatus: 'offline',
                        whitelistStatus: 'not_listed',
                        whitelistEntry: null,
                        banStatus: 'listed',
                        banEntry: {
                            playerName: 'Ada',
                            untilDate: '2075-01-01T00:00:00Z',
                            reason: 'test',
                            issuedByPlayerName: 'Console',
                        },
                    },
                    {
                        playerId: 'uid-s',
                        name: 'Sam',
                        roleCode: 'suplayer',
                        firstJoined: null,
                        lastJoined: null,
                        onlineStatus: 'unknown',
                        whitelistStatus: 'not_listed',
                        whitelistEntry: null,
                        banStatus: 'not_listed',
                        banEntry: null,
                    },
                    {
                        playerId: 'uid-both',
                        name: 'Morgan',
                        roleCode: 'suplayer',
                        firstJoined: null,
                        lastJoined: '11/29/2026 8:00 PM',
                        onlineStatus: 'offline',
                        whitelistStatus: 'listed',
                        whitelistEntry: {
                            playerName: 'Morgan',
                            untilDate: null,
                            reason: null,
                            issuedByPlayerName: 'Console',
                        },
                        banStatus: 'listed',
                        banEntry: {
                            playerName: 'Morgan',
                            untilDate: '3026-12-08T00:00:00Z',
                            reason: 'test',
                            issuedByPlayerName: 'Console',
                        },
                    },
                    {
                        playerId: 'uid-expired',
                        name: 'Expired Player',
                        roleCode: 'suplayer',
                        firstJoined: null,
                        lastJoined: '11/27/2026 8:00 PM',
                        onlineStatus: 'offline',
                        whitelistStatus: 'not_listed',
                        whitelistEntry: null,
                        banStatus: 'listed',
                        banEntry: {
                            playerName: 'Expired Player',
                            untilDate: '2000-01-01T00:00:00Z',
                            reason: 'test',
                            issuedByPlayerName: 'Console',
                        },
                    },
                ],
            }),
        })
    })

    await page.goto('/players')
    await expect(
        page.getByRole('heading', { name: 'Players', exact: true })
    ).toBeVisible()

    const rows = page.locator('tbody tr')
    await expect(rows).toHaveCount(5)
    await expect(rows.nth(0)).toContainText('Ada')
    await expect(rows.nth(1)).toContainText('Expired Player')
    await expect(rows.nth(2)).toContainText('Morgan')
    await expect(rows.nth(3)).toContainText('Sam')
    await expect(rows.nth(4)).toContainText('Zelda')
    await expect(rows.nth(4).getByRole('img', { name: 'Online' })).toBeVisible()
    await expect(rows.nth(0).getByRole('img', { name: 'Banned' })).toBeVisible()
    await expect(rows.nth(0).locator('[title="Banned"]')).toBeVisible()
    await expect(
        rows.nth(1).getByRole('img', { name: 'Expired ban' })
    ).toBeVisible()
    await expect(rows.nth(1).locator('[title="Expired ban"]')).toBeVisible()
    await expect(rows.nth(4).locator('[title="Whitelisted"]')).toBeVisible()
    await expect(
        rows.nth(2).getByRole('img', { name: 'Whitelisted and banned' })
    ).toBeVisible()
    await expect(
        rows.nth(3).getByRole('img', {
            name: 'Neither whitelisted nor banned',
        })
    ).toBeVisible()
    await expect(
        rows.nth(4).getByRole('img', { name: 'Whitelisted' })
    ).toBeVisible()
    await expect(
        page.getByRole('columnheader', { name: 'Status' })
    ).toBeVisible()
    await expect(
        page.getByRole('columnheader', { name: 'Access' })
    ).toBeVisible()
    await expect(
        page.getByRole('columnheader', { name: 'Access' }).getByRole('button')
    ).toHaveCount(0)
    await expect(
        page.getByRole('columnheader', { name: 'Last joined' })
    ).toBeVisible()
    await expect(page.locator('thead th')).toHaveText([
        'Status',
        'Name',
        'Last joined',
        'Role',
        'Access',
        'Actions',
    ])
    await expect(rows.nth(3)).toContainText('Never joined')
    await expect(
        page.getByRole('heading', { name: 'Whitelist', exact: true })
    ).toBeVisible()
    await expect(
        page.getByRole('switch', { name: 'Enable whitelist' })
    ).toHaveAttribute('aria-checked', 'true')
    await expect(
        page.getByRole('combobox', { name: 'Player name' })
    ).toBeVisible()
    await expect(page.locator('datalist option')).toHaveCount(3)

    await page
        .getByRole('group', { name: 'Player view' })
        .getByRole('button', { name: 'Whitelisted' })
        .click()
    await expect(rows).toHaveCount(2)
    await expect(rows.nth(0)).toContainText('Morgan')
    await expect(
        rows.nth(0).getByRole('img', { name: 'Whitelisted and banned' })
    ).toBeVisible()
    await expect(rows.nth(1)).toContainText('Zelda')
    await expect(
        page.getByRole('columnheader', { name: 'Expires at' })
    ).toHaveCount(0)
    await page
        .getByRole('group', { name: 'Player view' })
        .getByRole('button', { name: 'All' })
        .click()
    await expect(rows).toHaveCount(5)

    await page.getByRole('button', { name: 'Banned', exact: true }).click()
    await expect(rows).toHaveCount(3)
    await expect(
        page.getByRole('columnheader', { name: 'Expires at' })
    ).toBeVisible()
    await expect(page.locator('thead th')).toHaveText([
        'Status',
        'Name',
        'Last joined',
        'Role',
        'Expires at',
        'Access',
        'Actions',
    ])
    await expect(rows.nth(1)).toContainText('Expired')
    await expect(rows.nth(2)).toContainText('Permanent')
    await page.getByRole('button', { name: 'Actions for Morgan' }).click()
    const morganActions = page.getByRole('group', {
        name: 'Actions for Morgan',
    })
    await expect(
        morganActions.getByRole('button', { name: 'Unban' })
    ).toBeDisabled()
    await morganActions.getByRole('button', { name: 'Player details' }).click()
    const morganDetails = page.getByRole('dialog', { name: 'Morgan' })
    await expect(morganDetails).toContainText('Ban reason')
    await expect(morganDetails).toContainText('Issued by')
    await expect(morganDetails).toContainText('Console')
    await morganDetails
        .getByRole('button', { name: 'Close player details' })
        .click()
    await page.getByRole('button', { name: 'All', exact: true }).click()
    await expect(rows).toHaveCount(5)

    await page
        .getByRole('button', { name: 'Sort by Last joined, ascending' })
        .click()
    await expect(rows.nth(0)).toContainText('Expired Player')
    await expect(rows.nth(1)).toContainText('Morgan')
    await expect(rows.nth(4)).toContainText('Sam')

    await page.getByRole('button', { name: 'Sort by Role, ascending' }).click()
    await expect(rows.nth(0)).toContainText('Ada')

    await page.getByRole('button', { name: 'Sort by name, ascending' }).click()
    await expect(rows.nth(0)).toContainText('Ada')
    await expect(rows.nth(4)).toContainText('Zelda')
    await page.getByRole('button', { name: 'Sort by name, ascending' }).click()
    await expect(rows.nth(0)).toContainText('Zelda')
    await expect(rows.nth(4)).toContainText('Ada')

    await page.getByRole('button', { name: 'Actions for Ada' }).click()
    const adaActions = page.getByRole('group', { name: 'Actions for Ada' })
    await expect(
        adaActions.getByRole('button', { name: 'Change role' })
    ).toBeDisabled()
    await page.keyboard.press('Escape')

    await page.getByRole('button', { name: 'Actions for Zelda' }).click()
    const rowActions = page.getByRole('group', { name: 'Actions for Zelda' })
    await expect(
        rowActions.getByRole('button', { name: 'Kick' })
    ).toBeDisabled()
    await expect(rowActions.getByRole('button', { name: 'Ban' })).toBeDisabled()
    await expect(
        rowActions.getByRole('button', { name: 'Remove from whitelist' })
    ).toBeDisabled()
    await rowActions.getByRole('button', { name: 'Player details' }).click()
    const detailsDialog = page.getByRole('dialog', { name: 'Zelda' })
    await expect(detailsDialog).toBeVisible()
    await expect(detailsDialog).not.toContainText('Last joined')
    await expect(detailsDialog).toContainText('uid-z')
    await page.mouse.click(4, 4)
    await expect(detailsDialog).toBeHidden()

    await page.getByRole('button', { name: 'Actions for Zelda' }).click()
    await page
        .getByRole('group', { name: 'Actions for Zelda' })
        .getByRole('button', { name: 'Player details' })
        .click()
    await expect(detailsDialog).toBeVisible()
    await detailsDialog
        .getByRole('button', { name: 'Close player details' })
        .click()
    await expect(detailsDialog).toBeHidden()

    await page.getByRole('searchbox', { name: 'Search players' }).fill('uid-s')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Sam')

    await page.setViewportSize({ width: 375, height: 812 })
    await expect(
        page.getByRole('heading', { name: 'Whitelist', exact: true })
    ).toBeVisible()
    await expect(
        page.getByRole('combobox', { name: 'Player name' })
    ).toBeVisible()
    await page.getByRole('button', { name: 'Actions for Sam' }).click()
    const samActions = page.getByRole('group', { name: 'Actions for Sam' })
    await expect(
        samActions.getByRole('button', { name: 'Add to whitelist' })
    ).toBeDisabled()
    await page.keyboard.press('Escape')

    const mobileLayout = await page.evaluate(() => {
        const viewportWidth = document.documentElement.clientWidth
        const overflow = Array.from(document.querySelectorAll<HTMLElement>('*'))
            .map((element) => {
                const rect = element.getBoundingClientRect()
                return {
                    tag: element.tagName,
                    className:
                        typeof element.className === 'string'
                            ? element.className
                            : '',
                    right: Math.round(rect.right),
                    width: Math.round(rect.width),
                }
            })
            .filter((element) => element.right > viewportWidth + 1)
            .slice(0, 8)

        return {
            documentWidth: document.documentElement.scrollWidth,
            viewportWidth,
            overflow,
        }
    })
    expect(
        mobileLayout.documentWidth,
        JSON.stringify(mobileLayout.overflow, null, 2)
    ).toBeLessThanOrEqual(mobileLayout.viewportWidth)

    await expect
        .poll(() => playerRequests, { timeout: 5_000 })
        .toBeGreaterThan(1)
})

test('moderation confirms actions and toasts only after roster verification', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)

    try {
        const assignment = await page.request.put('/api/server/version', {
            data: { version: VERSION },
        })
        expect(assignment.status()).toBe(200)
        const start = await page.request.post('/api/server/start')
        expect(start.status()).toBe(200)
        await expect(page.getByText('running', { exact: true })).toBeVisible({
            timeout: 10_000,
        })

        let roster: Array<Record<string, unknown>> = [
            {
                playerId: 'uid-online',
                name: 'Online Player',
                roleCode: 'suplayer',
                firstJoined: null,
                lastJoined: null,
                onlineStatus: 'online',
                whitelistStatus: 'not_listed',
                whitelistEntry: null,
                banStatus: 'not_listed',
                banEntry: null,
            },
            {
                playerId: 'uid-offline',
                name: 'Offline Player',
                roleCode: 'suplayer',
                firstJoined: null,
                lastJoined: null,
                onlineStatus: 'offline',
                whitelistStatus: 'not_listed',
                whitelistEntry: null,
                banStatus: 'not_listed',
                banEntry: null,
            },
        ]
        await page.route('**/api/players', async (route) => {
            if (route.request().method() !== 'GET') {
                await route.continue()
                return
            }
            await route.fulfill({
                contentType: 'application/json',
                body: JSON.stringify({
                    players: roster,
                    whitelistEnabled: true,
                }),
            })
        })
        await page.route('**/api/players/uid-online/kick', async (route) => {
            expect(route.request().postDataJSON()).toEqual({
                reason: 'Repeated griefing',
            })
            roster = roster.map((player) =>
                player.playerId === 'uid-online'
                    ? { ...player, onlineStatus: 'offline' }
                    : player
            )
            await route.fulfill({
                status: 202,
                contentType: 'application/json',
                body: JSON.stringify({ accepted: true }),
            })
        })
        await page.route('**/api/players/uid-online/role', async (route) => {
            expect(route.request().method()).toBe('PUT')
            expect(route.request().postDataJSON()).toEqual({
                roleCode: 'crmod',
            })
            roster = roster.map((player) =>
                player.playerId === 'uid-online'
                    ? { ...player, roleCode: 'crmod' }
                    : player
            )
            await route.fulfill({
                status: 202,
                contentType: 'application/json',
                body: JSON.stringify({ accepted: true }),
            })
        })
        await page.route('**/api/players/uid-offline/ban', async (route) => {
            if (route.request().method() === 'POST') {
                expect(route.request().postDataJSON()).toEqual({
                    preset: 'seven_days',
                    reason: 'Repeated griefing',
                })
                roster = roster.map((player) =>
                    player.playerId === 'uid-offline'
                        ? {
                              ...player,
                              banStatus: 'listed',
                              banEntry: {
                                  playerName: 'Offline Player',
                                  untilDate: '2000-01-01T00:00:00Z',
                                  reason: 'Repeated griefing',
                                  issuedByPlayerName: 'Console',
                              },
                          }
                        : player
                )
                await route.fulfill({
                    status: 202,
                    contentType: 'application/json',
                    body: JSON.stringify({ accepted: true }),
                })
                return
            }

            expect(route.request().method()).toBe('DELETE')
            roster = roster.map((player) =>
                player.playerId === 'uid-offline'
                    ? { ...player, banStatus: 'not_listed', banEntry: null }
                    : player
            )
            await route.fulfill({
                status: 202,
                contentType: 'application/json',
                body: JSON.stringify({ accepted: true }),
            })
        })

        await page.goto('/players')

        await page
            .getByRole('button', { name: 'Actions for Online Player' })
            .click()
        await page
            .getByRole('group', { name: 'Actions for Online Player' })
            .getByRole('button', { name: 'Change role' })
            .click()
        const roleDialog = page.getByRole('dialog', {
            name: 'Change Online Player’s role?',
        })
        const rolePicker = roleDialog.getByRole('button', {
            name: 'Player role',
        })
        await expect(rolePicker).toContainText('Survival Player')
        await rolePicker.click()
        await page
            .getByRole('option', { name: /Creative Moderator.*crmod/ })
            .click()
        await expect(
            roleDialog.getByText(
                'Moderator privileges plus flight, game mode, and player commands.'
            )
        ).toBeVisible()
        await roleDialog
            .getByRole('button', { name: 'Change role', exact: true })
            .click()
        await expect(
            page.getByText(
                'Online Player’s role was changed to Creative Moderator.'
            )
        ).toBeVisible()
        await expect(
            page.locator('tbody tr').filter({ hasText: 'Online Player' })
        ).toContainText('Creative Moderator')

        await page
            .getByRole('button', { name: 'Actions for Online Player' })
            .click()
        await page
            .getByRole('group', { name: 'Actions for Online Player' })
            .getByRole('button', { name: 'Kick' })
            .click()
        const kickDialog = page.getByRole('dialog', {
            name: 'Kick Online Player?',
        })
        await kickDialog
            .getByRole('textbox', { name: 'Reason (optional)' })
            .fill('Repeated griefing')
        await kickDialog.getByRole('button', { name: 'Kick player' }).click()
        await expect(page.getByText('Online Player was kicked.')).toBeVisible()

        await page
            .getByRole('button', { name: 'Actions for Offline Player' })
            .click()
        await page
            .getByRole('group', { name: 'Actions for Offline Player' })
            .getByRole('button', { name: 'Ban' })
            .click()
        const banDialog = page.getByRole('dialog', {
            name: 'Ban Offline Player?',
        })
        await banDialog.getByRole('button', { name: 'Ban duration' }).click()
        await page.getByRole('option', { name: 'Permanent' }).click()
        await expect(
            banDialog.getByRole('textbox', { name: 'Reason (required)' })
        ).toHaveCount(0)
        await banDialog.getByRole('button', { name: 'Ban duration' }).click()
        await page.getByRole('option', { name: '7 days' }).click()
        await expect(
            banDialog.getByRole('button', { name: 'Apply ban' })
        ).toBeDisabled()
        await banDialog
            .getByRole('textbox', { name: 'Reason (required)' })
            .fill('Repeated griefing')
        await banDialog.getByRole('button', { name: 'Apply ban' }).click()
        await expect(page.getByText('Offline Player was banned.')).toBeVisible()

        await page
            .getByRole('group', { name: 'Player view' })
            .getByRole('button', { name: 'Banned' })
            .click()
        await expect(page.locator('tbody tr')).toHaveCount(1)
        await expect(page.locator('tbody tr')).toContainText('Expired')
        await expect(
            page.locator('tbody tr').getByRole('img', { name: 'Expired ban' })
        ).toBeVisible()
        await page
            .getByRole('button', { name: 'Actions for Offline Player' })
            .click()
        await page
            .getByRole('group', { name: 'Actions for Offline Player' })
            .getByRole('button', { name: 'Unban' })
            .click()
        await expect(
            page.getByText('Ban removed for Offline Player.')
        ).toBeVisible()
        await expect(page.getByRole('dialog')).toHaveCount(0)
    } finally {
        await page.request.post('/api/server/stop')
    }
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
    await expect(page.getByRole('navigation')).toHaveCount(0)
    await expect(
        page.getByRole('button', { name: 'Start', exact: true })
    ).toHaveCount(0)
})

test('Mods page keeps version selection separate from activation', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)

    const catalogRequests: URL[] = []
    await page.route('**/api/mods/catalog?**', async (route) => {
        catalogRequests.push(new URL(route.request().url()))
        await route.fulfill({
            contentType: 'application/json',
            body: JSON.stringify({
                versionSupported: true,
                items: [
                    {
                        modDbId: 12,
                        name: 'Fixture Mod',
                        summary: 'A version-matched catalog fixture.',
                        thumbnail: null,
                        side: 'both',
                        selectedRelease: {
                            releaseId: 44,
                            modId: 'fixture',
                            version: '1.0.0',
                            fileName: 'fixture-1.0.0.zip',
                            compatibleGameVersions: [VERSION],
                        },
                    },
                ],
            }),
        })
    })

    await page.goto('/mods?tab=explore')
    await expect(
        page.getByRole('heading', { name: 'Mods', exact: true })
    ).toBeVisible()
    await expect(page.getByRole('tab', { name: /Explore/ })).toHaveAttribute(
        'aria-selected',
        'true'
    )
    await expect(page.getByText('Fixture Mod')).toBeVisible()
    const searchField = page.getByRole('searchbox', { name: 'Search ModDB' })
    await searchField.fill('fixture')
    expect(catalogRequests).toHaveLength(1)
    await page.getByRole('button', { name: 'Search', exact: true }).click()
    await expect.poll(() => catalogRequests).toHaveLength(2)
    expect(catalogRequests[1].searchParams.get('q')).toBe('fixture')
    await page
        .getByRole('checkbox', {
            name: 'Only show releases compatible with this version',
        })
        .uncheck()
    await expect.poll(() => catalogRequests).toHaveLength(3)
    expect(catalogRequests[2].searchParams.get('q')).toBe('fixture')
    expect(catalogRequests[2].searchParams.get('compatibleOnly')).toBe('false')
    await expect(page.getByRole('button', { name: 'Add' })).toBeVisible()

    const assigned = await page.request.get('/api/server/version')
    const assignedBeforeSelection = await assigned.json()
    await page.getByRole('tab', { name: /My mods/ }).click()
    await expect(page.getByText('This version has no mods yet.')).toBeVisible()
    const assignedAfterSelection = await page.request.get('/api/server/version')
    expect(await assignedAfterSelection.json()).toEqual(assignedBeforeSelection)
})

test('Mods waits for the assigned version before persisting a fallback', async ({
    page,
}) => {
    await loginAsAdmin(page)
    let releaseAssigned: () => void = () => {}
    const assignedReady = new Promise<void>((resolve) => {
        releaseAssigned = resolve
    })
    await page.route('**/api/versions', (route) =>
        route.fulfill({
            json: {
                versions: ['1.22.8', '1.22.7'].map((name) => ({
                    name,
                    install: { folderPresent: true },
                })),
            },
        })
    )
    await page.route('**/api/server/version', async (route) => {
        await assignedReady
        await route.fulfill({ json: { version: '1.22.7' } })
    })
    await page.route('**/api/mods/versions/*', (route) =>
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

    try {
        await page.goto('/mods')
        await expect(
            page.getByRole('button', { name: 'Game version' })
        ).toContainText('1.22.8')
        await expect(page).not.toHaveURL(/version=/)
    } finally {
        releaseAssigned()
    }

    await expect(
        page.getByRole('button', { name: 'Game version' })
    ).toContainText('1.22.7')
    await expect(page).toHaveURL(/version=1.22.7/)
})

test('empty runner imports exact mods and reviews compatibility without switching versions', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion('1.22.7')
    seedVersion('1.22.8')
    expect(
        (
            await page.request.put('/api/server/version', {
                data: { version: '1.22.7' },
            })
        ).status()
    ).toBe(200)
    const source = {
        modId: 'fixture',
        modDbId: 12,
        releaseId: 44,
        name: 'Fixture Mod',
        version: '1.0.0',
        fileName: 'fixture-1.0.0.zip',
        dependencies: {},
    }
    let imported = false
    let requested: Record<string, unknown> | null = null
    await page.route('**/api/server/version', (route) =>
        route.fulfill({ json: { version: '1.22.7' } })
    )
    await page.route('**/api/mods/versions/1.22.8/import-sources', (route) =>
        route.fulfill({
            json: {
                sources: [{ version: '1.22.7', revision: 3, modCount: 1 }],
            },
        })
    )
    await page.route('**/api/mods/versions/1.22.8/import', (route) => {
        requested = route.request().postDataJSON() as Record<string, unknown>
        imported = true
        return route.fulfill({
            status: 202,
            json: {
                id: 'import-fixture',
                gameVersion: '1.22.8',
                state: 'queued',
                bytes: 0,
                error: null,
            },
        })
    })
    await page.route('**/api/mods/operations/import-fixture', (route) =>
        route.fulfill({
            json: {
                id: 'import-fixture',
                gameVersion: '1.22.8',
                state: 'done',
                bytes: 100,
                error: null,
            },
        })
    )
    await page.route('**/api/mods/versions/1.22.8/check', (route) =>
        route.fulfill({
            json: {
                schemaVersion: 1,
                gameVersion: '1.22.8',
                revision: 1,
                mods: [source],
                check: {
                    checkedAt: Math.floor(Date.now() / 1000),
                    stale: false,
                    entries: {
                        fixture: {
                            status: 'no_compatible_release',
                            candidate: null,
                            issues: [],
                        },
                    },
                },
            },
        })
    )
    await page.route('**/api/mods/versions/1.22.*', (route) => {
        const isSource = new URL(route.request().url()).pathname.endsWith(
            '/1.22.7'
        )
        return route.fulfill({
            json: {
                schemaVersion: 1,
                gameVersion: isSource ? '1.22.7' : '1.22.8',
                revision: isSource ? 3 : imported ? 1 : 0,
                mods: isSource || imported ? [source] : [],
                check: null,
            },
        })
    })
    await page.goto('/config')
    await page.getByRole('button', { name: 'Version', exact: true }).click()
    await page.getByRole('option', { name: /1\.22\.8/ }).click()
    await page.getByRole('button', { name: 'Manage mods' }).click()
    await expect(page).toHaveURL(/\/mods\?tab=my-mods&version=1\.22\.8/)
    await expect(page.getByText('A clean start')).toBeVisible()
    await page
        .getByRole('button', { name: 'Import from another runner' })
        .click()
    await expect(
        page.getByRole('dialog', { name: 'Import mods' })
    ).toContainText('1.22.7 · 1 mods')
    await page
        .getByRole('dialog')
        .getByRole('button', { name: 'Import from another runner' })
        .click()
    await expect(page.getByText('Fixture Mod')).toBeVisible()
    await expect(page.getByText('No compatible release')).toBeVisible()
    expect(requested).toEqual({
        sourceVersion: '1.22.7',
        expectedSourceRevision: 3,
        expectedTargetRevision: 0,
    })
    await page.getByRole('button', { name: 'Game version' }).click()
    await page.getByRole('option', { name: /1\.22\.7/ }).click()
    await expect(page.getByText('Fixture Mod')).toBeVisible()
    expect(
        await (await page.request.get('/api/server/version')).json()
    ).toEqual({
        version: '1.22.7',
    })
})

test('Explore blocks a second add while the first request is pending', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)
    let releaseAdd: () => void = () => {}
    const addReady = new Promise<void>((resolve) => {
        releaseAdd = resolve
    })
    let requests = 0
    await page.route('**/api/mods/catalog?**', (route) =>
        route.fulfill({
            json: {
                versionSupported: true,
                nextOffset: null,
                items: [
                    {
                        modDbId: 12,
                        name: 'Fixture Mod',
                        summary: 'Test',
                        side: 'both',
                        selectedRelease: {
                            releaseId: 20,
                            version: '1.0.0',
                            compatibleGameVersions: [VERSION],
                        },
                    },
                ],
            },
        })
    )
    await page.route('**/api/mods/versions/*/entries', async (route) => {
        requests++
        await addReady
        await route.fulfill({
            status: 202,
            json: {
                id: 'test-add',
                gameVersion: VERSION,
                state: 'queued',
                bytes: 0,
                error: null,
            },
        })
    })
    await page.route('**/api/mods/operations/*', (route) =>
        route.fulfill({
            json: {
                id: 'test-add',
                gameVersion: VERSION,
                state: 'done',
                bytes: 0,
                error: null,
            },
        })
    )

    try {
        await page.goto('/mods?tab=explore')
        const add = page.getByRole('button', { name: 'Add', exact: true })
        await add.click()
        await expect(add).toBeDisabled()
        expect(requests).toBe(1)
    } finally {
        releaseAdd()
    }

    await expect(
        page.locator('[role="status"]').filter({ hasText: 'Added' })
    ).toHaveCount(1)
    expect(requests).toBe(1)
})

test('Explore marks the assigned version and pages sorted catalog without sorting searches', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)
    seedVersion('1.22.6')
    await page.route('**/api/server/version', (route) =>
        route.fulfill({ json: { version: VERSION } })
    )
    const requests: URL[] = []
    await page.route('**/api/mods/catalog?**', (route) => {
        const url = new URL(route.request().url())
        requests.push(url)
        const offset = Number(url.searchParams.get('offset'))
        return route.fulfill({
            json: {
                versionSupported: true,
                items: [
                    {
                        modDbId: offset + 1,
                        name: `Catalog Mod ${offset + 1}`,
                        summary: '',
                        side: 'both',
                        selectedRelease: null,
                    },
                    ...(offset
                        ? [
                              {
                                  modDbId: 1,
                                  name: 'Catalog Mod 1',
                                  summary: '',
                                  side: 'both',
                                  selectedRelease: null,
                              },
                          ]
                        : []),
                ],
                nextOffset: offset === 0 ? 16 : null,
            },
        })
    })

    await page.goto('/mods?tab=explore&version=1.22.6')
    const versionPicker = page.getByRole('button', { name: 'Game version' })
    await versionPicker.click()
    await expect(
        page.getByRole('option', { name: `${VERSION} Current` })
    ).toBeVisible()
    await expect(
        page.getByRole('option', { name: '1.22.6' })
    ).not.toContainText('Current')
    await page.getByRole('option', { name: `${VERSION} Current` }).click()
    await expect(versionPicker).toContainText('Current')

    await expect(page.getByText('Catalog Mod 1')).toBeVisible()
    expect(requests[0].searchParams.get('sort')).toBe('recent')
    expect(requests[0].searchParams.get('offset')).toBe('0')
    await page.getByRole('button', { name: 'Load more mods' }).click()
    await expect(page.getByText('Catalog Mod 17')).toBeVisible()
    await expect(
        page.getByRole('button', {
            name: 'View details for Catalog Mod 1',
            exact: true,
        })
    ).toHaveCount(1)
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('16')
    await expect(
        page.getByRole('button', { name: 'Load more mods' })
    ).toHaveCount(0)

    await page
        .getByRole('combobox', { name: 'Sort by' })
        .selectOption('downloads')
    await expect
        .poll(() => requests.at(-1)?.searchParams.get('sort'))
        .toBe('downloads')
    await expect(page.getByText('Catalog Mod 17')).toHaveCount(0)
    await page.getByRole('searchbox', { name: 'Search ModDB' }).fill('catalog')
    await page.getByRole('button', { name: 'Search', exact: true }).click()
    await expect
        .poll(() => requests.at(-1)?.searchParams.get('q'))
        .toBe('catalog')
    expect(requests.at(-1)?.searchParams.get('sort')).toBe('recent')
    await expect(page.getByRole('combobox', { name: 'Sort by' })).toHaveCount(0)
})

test('release pages select older versions and add completion shows one toast', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)
    let revision = 0
    let assetId: number | null = 68592
    await page.route('**/api/mods/catalog?**', (route) =>
        route.fulfill({
            json: {
                versionSupported: true,
                items: [
                    {
                        modDbId: 12,
                        name: 'Fixture Mod',
                        summary: 'Test',
                        side: 'both',
                        selectedRelease: { releaseId: 20, version: '20.0.0' },
                    },
                    {
                        modDbId: 13,
                        name: 'Second Mod',
                        summary: 'Another compatible mod',
                        side: 'both',
                        selectedRelease: { releaseId: 21, version: '1.0.0' },
                    },
                ],
            },
        })
    )
    await page.route('**/api/mods/catalog/12?**', (route) =>
        route.fulfill({
            json: {
                modDbId: 12,
                assetId,
                name: 'Fixture Mod',
                description: 'Test',
                descriptionHtml: [
                    '<p>Formatted <strong>ModDB</strong> description.</p>',
                    ...Array.from(
                        { length: 32 },
                        (_, index) =>
                            `<p>Long description paragraph ${index + 1}.</p>`
                    ),
                    '<script>window.modDescriptionXss = true</script>',
                    '<a href="javascript:alert(1)">Unsafe link</a>',
                    '<a href="#details">Local link</a>',
                    '<img src="https://attacker.example/pixel.png">',
                    '<img src="//content.invisioncic.com/r268468/monthly_2022_01/craftz.png">',
                ].join(''),
                side: 'both',
                releases: Array.from({ length: 10 }, (_, index) => ({
                    releaseId: index + 1,
                    version: `${index + 1}.0.0`,
                    compatibleGameVersions:
                        index === 0
                            ? [
                                  VERSION,
                                  '1.22.6',
                                  '1.22.5',
                                  '1.22.4',
                                  '1.22.3',
                                  '1.22.2',
                                  '1.22.1',
                              ]
                            : [VERSION],
                })),
            },
        })
    )
    await page.route('**/api/mods/operations/**', (route) =>
        route.fulfill({
            json: {
                id: 'test-add',
                gameVersion: VERSION,
                state: 'done',
                bytes: 42,
                error: null,
            },
        })
    )
    await page.route('**/api/mods/versions/**', async (route) => {
        const path = new URL(route.request().url()).pathname
        if (path.endsWith('/entries') && route.request().method() === 'POST') {
            expect(route.request().postDataJSON().releaseId).toBe(9)
            revision = 1
            await route.fulfill({
                status: 202,
                json: {
                    id: 'test-add',
                    gameVersion: VERSION,
                    state: 'queued',
                    bytes: 0,
                    error: null,
                },
            })
        } else {
            await route.fulfill({
                json: {
                    schemaVersion: 1,
                    gameVersion: VERSION,
                    revision,
                    mods: revision
                        ? [
                              {
                                  modId: 'fixture',
                                  modDbId: 12,
                                  name: 'Fixture Mod',
                                  version: '9.0.0',
                                  releaseId: 9,
                                  thumbnailFileName: 'fixture.png',
                                  sizeBytes: 42,
                                  dependencies: {},
                              },
                          ]
                        : [],
                    check: null,
                },
            })
        }
    })
    await page.route('**/entries/fixture/thumbnail', (route) =>
        route.fulfill({
            contentType: 'image/png',
            body: Buffer.from(
                'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL/nwAAAABJRU5ErkJggg==',
                'base64'
            ),
        })
    )
    await page.goto('/mods?tab=explore')
    const detailsButton = page.getByRole('button', {
        name: 'View details for Fixture Mod',
    })
    await expect(detailsButton).toHaveCSS('cursor', 'pointer')
    await detailsButton.focus()
    await page.keyboard.press('Enter')
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByText('ModDB', { exact: true })).toBeVisible()
    await expect(dialog.locator('script')).toHaveCount(0)
    await expect(dialog.locator('a[href^="javascript:"]')).toHaveCount(0)
    const localLink = dialog.getByText('Local link', { exact: true })
    await expect(localLink).toBeVisible()
    await expect(localLink).not.toHaveAttribute('href', /.+/)
    await expect(dialog.locator('img[src*="attacker.example"]')).toHaveCount(0)
    await expect(
        dialog.locator('img[src^="https://content.invisioncic.com/"]')
    ).toHaveAttribute('loading', 'lazy')
    await expect(
        dialog.getByRole('button', { name: 'Add', exact: true })
    ).toBeEnabled()
    await expect(
        dialog.getByText(VERSION, { exact: true }).first()
    ).toBeVisible()
    await dialog.getByText('Show 1 more').click()
    await expect(dialog.getByText('1.22.1', { exact: true })).toBeVisible()
    await expect(
        dialog.getByRole('link', { name: 'Open on ModDB' })
    ).toHaveAttribute('href', 'https://mods.vintagestory.at/show/mod/68592')
    const scrollArea = dialog.locator('.dialog-scroll')
    const footer = dialog.locator('.dialog-footer')
    const modDbLink = dialog.getByRole('link', { name: 'Open on ModDB' })
    const addButton = dialog.getByRole('button', { name: 'Add', exact: true })
    for (const viewport of [
        { width: 1280, height: 720 },
        { width: 375, height: 812 },
    ]) {
        await page.setViewportSize(viewport)
        await expect(footer).toBeInViewport()
        const linkBox = await modDbLink.boundingBox()
        const addButtonBox = await addButton.boundingBox()
        expect(linkBox).not.toBeNull()
        expect(addButtonBox).not.toBeNull()
        if (linkBox && addButtonBox) {
            expect(addButtonBox.x).toBeGreaterThan(linkBox.x + linkBox.width)
        }
        await expect(scrollArea).toBeVisible()
        expect(
            await scrollArea.evaluate(
                (element) => element.scrollHeight > element.clientHeight
            )
        ).toBe(true)
        const footerBefore = await footer.boundingBox()
        await scrollArea.evaluate((element) => {
            element.scrollTop = element.scrollHeight
        })
        await expect(footer).toBeInViewport()
        const footerAfter = await footer.boundingBox()
        expect(footerBefore).not.toBeNull()
        expect(footerAfter).not.toBeNull()
        if (footerBefore && footerAfter) {
            expect(Math.abs(footerAfter.y - footerBefore.y)).toBeLessThan(1)
        }
        await scrollArea.evaluate((element) => {
            element.scrollTop = 0
        })
    }
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(detailsButton).toBeFocused()
    await detailsButton.click()
    const reopenedDialog = page.getByRole('dialog')
    await expect(
        reopenedDialog.getByText('1.0.0', { exact: true })
    ).toBeVisible()
    await expect(
        reopenedDialog.getByText('9.0.0', { exact: true })
    ).toHaveCount(0)
    await reopenedDialog.getByRole('button', { name: 'Next' }).click()
    await expect(
        reopenedDialog.getByText('9.0.0', { exact: true })
    ).toBeVisible()
    await reopenedDialog.getByRole('button', { name: 'Select' }).first().click()
    await expect(
        page.locator('[role="status"]').filter({ hasText: 'Added' })
    ).toHaveCount(1)
    await reopenedDialog.getByRole('button', { name: 'Close' }).click()
    await expect(
        page
            .getByRole('listitem')
            .filter({ hasText: 'Second Mod' })
            .getByRole('button', { name: 'Add' })
    ).toBeEnabled()
    await page.getByRole('tab', { name: /My mods/ }).click()
    await expect(
        page.locator('img[src*="/entries/fixture/thumbnail"]')
    ).toBeVisible()
    assetId = null
    await page.reload()
    await expect(
        page.locator('img[src*="/entries/fixture/thumbnail"]')
    ).toBeVisible()
    await page.getByRole('tab', { name: /Explore/ }).click()
    await page
        .getByRole('button', { name: 'View details for Fixture Mod' })
        .click()
    await expect(
        page.getByRole('dialog').getByRole('link', { name: 'Open on ModDB' })
    ).toHaveCount(0)
    await expect(
        page.getByRole('dialog').getByRole('button', { name: 'Select' }).first()
    ).toBeEnabled()
})

test('details dialog Add stages the catalog-selected release', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)
    seedVersion('1.22.6')
    await page.setViewportSize({ width: 375, height: 812 })
    await page.route('**/api/server/version', (route) =>
        route.fulfill({ json: { version: '1.22.6' } })
    )
    let addedReleaseId: number | undefined

    await page.route('**/api/mods/catalog?**', (route) =>
        route.fulfill({
            json: {
                versionSupported: true,
                nextOffset: null,
                items: [
                    {
                        modDbId: 12,
                        name: 'Fixture Mod',
                        summary: 'Test',
                        side: 'both',
                        selectedRelease: {
                            releaseId: 44,
                            version: '1.0.0',
                            compatibleGameVersions: [VERSION],
                        },
                    },
                ],
            },
        })
    )
    await page.route('**/api/mods/catalog/12?**', (route) =>
        route.fulfill({
            json: {
                modDbId: 12,
                assetId: null,
                name: 'Fixture Mod',
                description: 'Test',
                descriptionHtml: '<p>Test</p>',
                side: 'both',
                thumbnail: null,
                releases: [
                    {
                        releaseId: 44,
                        modId: 'fixture',
                        version: '1.0.0',
                        fileName: 'fixture.zip',
                        compatibleGameVersions: [VERSION, '1.22.6'],
                    },
                ],
            },
        })
    )
    await page.route('**/api/mods/versions/*/entries', async (route) => {
        addedReleaseId = route.request().postDataJSON().releaseId
        await route.fulfill({
            status: 202,
            json: {
                id: 'dialog-add',
                gameVersion: VERSION,
                state: 'queued',
                bytes: 0,
                error: null,
            },
        })
    })
    await page.route('**/api/mods/operations/dialog-add', (route) =>
        route.fulfill({
            json: {
                id: 'dialog-add',
                gameVersion: VERSION,
                state: 'done',
                bytes: 42,
                error: null,
            },
        })
    )

    await page.goto(`/mods?tab=explore&version=${VERSION}`)
    await page
        .getByRole('button', { name: 'View details for Fixture Mod' })
        .click()
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByText('1.22.6', { exact: true })).toHaveClass(
        /text-success/
    )
    await expect(dialog.getByText(VERSION, { exact: true })).toHaveClass(
        /text-text-muted/
    )
    const releaseListBox = await dialog.getByRole('list').boundingBox()
    const addButton = dialog.getByRole('button', { name: 'Add', exact: true })
    const addButtonBox = await addButton.boundingBox()
    expect(releaseListBox).not.toBeNull()
    expect(addButtonBox).not.toBeNull()
    if (releaseListBox && addButtonBox) {
        expect(addButtonBox.y).toBeGreaterThan(
            releaseListBox.y + releaseListBox.height - 1
        )
    }
    await addButton.click()

    await expect.poll(() => addedReleaseId).toBe(44)
    await expect(
        page.locator('[role="status"]').filter({ hasText: 'Added' })
    ).toHaveCount(1)
})

test('failed add shows an error toast after the job finishes', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)
    await page.route('**/api/mods/catalog?**', (route) =>
        route.fulfill({
            json: {
                versionSupported: true,
                items: [
                    {
                        modDbId: 12,
                        name: 'Fixture Mod',
                        summary: 'Test',
                        side: 'both',
                        selectedRelease: { releaseId: 44, version: '1.0.0' },
                    },
                ],
            },
        })
    )
    await page.route('**/api/mods/versions/**/entries', (route) =>
        route.fulfill({
            status: 202,
            json: {
                id: 'failed-add',
                gameVersion: VERSION,
                state: 'queued',
                bytes: 0,
                error: null,
            },
        })
    )
    await page.route('**/api/mods/operations/failed-add', (route) =>
        route.fulfill({
            json: {
                id: 'failed-add',
                gameVersion: VERSION,
                state: 'failed',
                bytes: 0,
                error: 'invalid_archive',
            },
        })
    )
    await page.goto('/mods?tab=explore')
    await page.getByRole('button', { name: 'Add', exact: true }).click()
    await expect(
        page.locator('[role="status"]').filter({
            hasText: 'Could not complete the mod action.',
        })
    ).toHaveCount(1)
})

test('Review releases keeps My mods, its filter and selected version', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion('1.22.7')
    seedVersion('1.22.8')
    await page.route('**/api/mods/versions/1.22.8', (route) =>
        route.fulfill({
            json: {
                schemaVersion: 1,
                gameVersion: '1.22.8',
                revision: 1,
                mods: [
                    {
                        modId: 'compatible',
                        modDbId: 12,
                        name: 'Compatible Mod',
                        version: '1.0.0',
                        releaseId: 44,
                        dependencies: {},
                    },
                    {
                        modId: 'needs-review',
                        modDbId: 13,
                        name: 'Needs Review Mod',
                        version: '1.0.0',
                        releaseId: 46,
                        dependencies: {},
                    },
                ],
                check: {
                    checkedAt: Math.floor(Date.now() / 1000),
                    stale: false,
                    entries: {
                        compatible: {
                            status: 'compatible',
                            issues: [],
                            candidate: null,
                        },
                        'needs-review': {
                            status: 'update_required',
                            issues: [],
                            candidate: null,
                        },
                    },
                },
            },
        })
    )
    await page.route('**/api/mods/catalog/13?**', (route) =>
        route.fulfill({
            json: {
                modDbId: 13,
                assetId: null,
                name: 'Needs Review Mod',
                description: 'Review available releases.',
                side: 'both',
                thumbnail: null,
                releases: [
                    {
                        releaseId: 46,
                        modId: 'needs-review',
                        version: '1.0.0',
                        fileName: 'needs-review.zip',
                        compatibleGameVersions: ['1.22.7'],
                    },
                    {
                        releaseId: 47,
                        modId: 'needs-review',
                        version: '2.0.0',
                        fileName: 'needs-review-2.zip',
                        compatibleGameVersions: ['1.22.8'],
                    },
                ],
            },
        })
    )

    await page.goto('/mods?tab=my-mods&version=1.22.8')
    await page.getByRole('checkbox', { name: 'Needs attention' }).check()
    await expect(page.getByText('Compatible Mod')).toHaveCount(0)
    const review = page
        .getByRole('listitem')
        .filter({ hasText: 'Needs Review Mod' })
        .getByRole('button', { name: 'Review releases' })
    await review.click()

    const dialog = page.getByRole('dialog', { name: 'Needs Review Mod' })
    await expect(dialog.getByText('2.0.0', { exact: true })).toBeVisible()
    await expect(page.getByRole('tab', { name: /My mods/ })).toHaveAttribute(
        'aria-selected',
        'true'
    )
    await expect(page).toHaveURL(/\/mods\?tab=my-mods&version=1\.22\.8$/)
    await expect(
        page.getByRole('button', { name: 'Game version' })
    ).toContainText('1.22.8')

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(review).toBeFocused()
    await expect(
        page.getByRole('checkbox', { name: 'Needs attention' })
    ).toBeChecked()
    await expect(page.getByText('Compatible Mod')).toHaveCount(0)
    await expect(page.getByText('Needs Review Mod')).toBeVisible()
    await expect(page).toHaveURL(/\/mods\?tab=my-mods&version=1\.22\.8$/)
})

test('My mods checks, filters, updates and removes without activating a runner', async ({
    page,
}) => {
    await loginAsAdmin(page)
    seedVersion(VERSION)

    let revision = 2
    let mods = [
        {
            modId: 'fixture',
            modDbId: 12,
            name: 'Fixture Mod',
            version: '1.0.0',
            releaseId: 44,
            sizeBytes: 1200,
            dependencies: {},
        },
        {
            modId: 'another',
            modDbId: 13,
            name: 'Another Mod',
            version: '1.0.0',
            releaseId: 46,
            sizeBytes: 1200,
            dependencies: { fixture: '*' },
        },
    ]
    let check: Record<string, unknown> | null = null
    const manifest = () => ({
        schemaVersion: 1,
        gameVersion: VERSION,
        revision,
        mods,
        check,
    })
    const assignedBeforeMods = await (
        await page.request.get('/api/server/version')
    ).json()
    await page.route('**/api/mods/operations/**', (route) =>
        route.fulfill({
            contentType: 'application/json',
            body: JSON.stringify({
                id: 'test-update',
                gameVersion: VERSION,
                state: 'done',
                bytes: 2400,
                error: null,
            }),
        })
    )
    await page.route('**/api/mods/versions/**', async (route) => {
        const path = new URL(route.request().url()).pathname
        const method = route.request().method()
        if (path.endsWith('/check') && method === 'POST') {
            check = {
                checkedAt: Math.floor(Date.now() / 1000),
                entries: {
                    fixture: {
                        status: 'update_available',
                        issues: [],
                        candidate: { releaseId: 45, version: '2.0.0' },
                    },
                    another: {
                        status: 'update_required',
                        issues: [],
                        candidate: { releaseId: 48, version: '2.0.0' },
                    },
                },
            }
        } else if (path.endsWith('/update-all') && method === 'POST') {
            const body = route.request().postDataJSON()
            expect(body.expectedRevision).toBe(revision)
            expect(body.entries).toHaveLength(2)
            revision++
            mods = mods.map((mod) => ({
                ...mod,
                version: '2.0.0',
                releaseId: mod.modId === 'fixture' ? 45 : 48,
            }))
            check = null
            await route.fulfill({
                status: 202,
                contentType: 'application/json',
                body: JSON.stringify({
                    id: 'test-update',
                    gameVersion: VERSION,
                    state: 'queued',
                    bytes: 0,
                    error: null,
                }),
            })
            return
        } else if (path.endsWith('/entries/fixture') && method === 'DELETE') {
            expect(route.request().postDataJSON().expectedRevision).toBe(
                revision
            )
            revision++
            mods = mods.filter((mod) => mod.modId !== 'fixture')
            check = null
        }
        await route.fulfill({
            contentType: 'application/json',
            body: JSON.stringify(manifest()),
        })
    })

    await page.goto('/mods?tab=my-mods')
    await expect(page.getByText('Fixture Mod')).toBeVisible()
    await page.getByRole('button', { name: 'Refresh compatibility' }).click()
    await expect(page.getByText('Update required')).toBeVisible()
    await page.getByRole('checkbox', { name: 'Needs attention' }).check()
    await expect(page.getByText('Fixture Mod')).not.toBeVisible()
    await expect(page.getByText('Another Mod')).toBeVisible()
    await page.getByRole('checkbox', { name: 'Needs attention' }).uncheck()
    await page.getByRole('button', { name: 'Update all (2)' }).click()
    const updateDialog = page.getByRole('dialog')
    await expect(updateDialog).toBeVisible()
    await updateDialog.getByRole('button', { name: 'Update all (2)' }).click()
    await expect(page.getByText('Updated', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: 'View My mods' }).click()
    await expect(page.getByText('Updated', { exact: true })).not.toBeVisible()
    await expect(page.getByText('fixture · 2.0.0')).toBeVisible()
    await page
        .getByRole('listitem')
        .filter({ hasText: 'Fixture Mod' })
        .getByRole('button', { name: 'Remove' })
        .click()
    const removeDialog = page.getByRole('dialog')
    await expect(removeDialog).toContainText(
        'Other mods depend on this mod: Another Mod.'
    )
    await removeDialog.getByRole('button', { name: 'Remove' }).click()
    await expect(page.getByText('Fixture Mod')).not.toBeVisible()
    await page.reload()
    await expect(page.getByText('Another Mod')).toBeVisible()
    await expect(page.getByText('Fixture Mod')).not.toBeVisible()
    const assigned = await page.request.get('/api/server/version')
    expect(await assigned.json()).toEqual(assignedBeforeMods)
})
