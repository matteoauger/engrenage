import { expect, test } from '@playwright/test'

test('dashboard groups game server and world cards responsively', async ({
    page,
}) => {
    const bootstrapPassword = 'engrenage-e2e-password'
    const temporaryPassword = 'engrenage-dashboard-test-password'
    const login = await page.request.post('/api/auth/login', {
        data: { username: 'admin', password: bootstrapPassword },
    })
    expect(login.ok()).toBe(true)
    const loginData = (await login.json()) as { mustChangePassword: boolean }
    if (loginData.mustChangePassword) {
        const change = await page.request.post('/api/auth/change-password', {
            data: {
                currentPassword: bootstrapPassword,
                newPassword: temporaryPassword,
            },
        })
        expect(change.ok()).toBe(true)
    }

    await page.route('**/api/server/metrics', (route) =>
        route.fulfill({
            status: 200,
            contentType: 'application/json',
            body: JSON.stringify({
                process: {
                    cpuPercent: 123.4,
                    cpuCapacityCores: 4,
                    residentBytes: 512 * 1024 * 1024,
                    memoryCapacityBytes: 1024 * 1024 * 1024,
                    observedAtMs: Date.now(),
                },
                playersOnline: 2,
                playersObservedAtMs: Date.now(),
                gameTime: {
                    value: '1. May, Year 0, 11:49',
                    observedAtMs: Date.now(),
                },
                temporalStorm: {
                    value: { state: 'upcoming', days: 0.1 },
                    observedAtMs: Date.now(),
                },
                worldMode: {
                    value: 'survival',
                    observedAtMs: Date.now(),
                },
            }),
        })
    )
    await page.setViewportSize({ width: 375, height: 812 })
    await page.goto('/')

    const gameServer = page.locator('section').filter({
        has: page.getByRole('heading', { name: 'Game server', level: 2 }),
    })
    const cards = gameServer.locator(':scope > div.grid > div')
    const cardPositions = () =>
        cards.evaluateAll((elements) =>
            elements.map((element) => {
                const { x, y, width } = element.getBoundingClientRect()
                return { x, y, width }
            })
        )

    await expect(cards).toHaveCount(4)
    await expect(
        gameServer.getByRole('heading', { name: 'Server', level: 3 })
    ).toBeVisible()
    await expect(
        gameServer.getByRole('heading', { name: 'Players', level: 3 })
    ).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Backend' })).toHaveCount(0)
    await expect(page.getByText('CPU', { exact: true })).toBeVisible()
    await expect(page.getByText('RAM', { exact: true })).toBeVisible()
    await expect(page.getByText('Network throughput')).toHaveCount(0)
    await expect(
        page.getByRole('heading', { name: 'Server performance', level: 2 })
    ).toHaveCount(0)
    await expect(page.getByText('Vintage Story time')).toBeVisible()
    await expect(page.getByText('Next temporal storm')).toBeVisible()
    await expect(page.getByText('World mode')).toBeVisible()
    await expect(page.getByText('50.0%')).toBeVisible()
    await expect(page.getByText(/512 MiB of 1 GiB capacity/)).toBeVisible()
    await expect(page.getByRole('meter', { name: 'RAM' })).toHaveAttribute(
        'aria-valuenow',
        '50'
    )
    await expect(page.getByText('30.9%')).toBeVisible()
    await expect(page.getByText(/1\.23 of 4\.00 cores/)).toBeVisible()
    await expect(
        page.getByText(/Vintage Story process|VS resident memory/)
    ).toHaveCount(0)
    await expect(page.getByText('Imminent')).toBeVisible()
    await expect(
        page.getByRole('heading', { name: 'World', exact: true })
    ).toBeVisible()
    await expect(
        page.getByRole('meter', { name: 'Ticks per second' })
    ).toHaveCount(0)
    await expect(
        page.getByText(/Updated at|Waiting for a reliable reading/)
    ).toHaveCount(0)
    expect(
        await page.evaluate(
            () => document.documentElement.scrollWidth <= window.innerWidth
        )
    ).toBe(true)
    const mobile = await cardPositions()
    expect(mobile[0].y).toBeLessThan(mobile[1].y)
    expect(mobile[1].y).toBeLessThan(mobile[2].y)
    expect(mobile[2].y).toBeLessThan(mobile[3].y)

    await page.setViewportSize({ width: 1024, height: 900 })
    const tablet = await cardPositions()
    expect(tablet[0].y).toBe(tablet[1].y)
    expect(tablet[2].y).toBe(tablet[3].y)
    expect(tablet[0].y).toBeLessThan(tablet[2].y)
    expect(
        await page.evaluate(
            () => document.documentElement.scrollWidth <= window.innerWidth
        )
    ).toBe(true)

    await page.setViewportSize({ width: 1600, height: 900 })
    const desktop = await cardPositions()
    expect(desktop.every((card) => card.y === desktop[0].y)).toBe(true)
    expect(desktop.every((card) => card.width === desktop[0].width)).toBe(true)
    expect(
        await page.evaluate(
            () => document.documentElement.scrollWidth <= window.innerWidth
        )
    ).toBe(true)
    await expect(page.getByText('Network throughput')).toHaveCount(0)
    await expect(page.getByText('Vintage Story time')).toBeVisible()

    if (loginData.mustChangePassword) {
        const restore = await page.request.post('/api/auth/change-password', {
            data: {
                currentPassword: temporaryPassword,
                newPassword: bootstrapPassword,
            },
        })
        expect(restore.ok()).toBe(true)
    }
})
