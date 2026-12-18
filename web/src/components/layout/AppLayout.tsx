import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { NavLink, Outlet } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useQueryClient } from '@tanstack/react-query'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faBars } from '@fortawesome/free-solid-svg-icons'
import { apiPost } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import { cn } from '../../lib/cn'
import { useMe } from '../../hooks/useMe'
import { StatusWsProvider } from '../../hooks/StatusWsProvider'
import { LanguageSwitcher } from '../language/LanguageSwitcher'
import { Button } from '../ui/Button'
import { ServerControls } from './ServerControls'

/**
 * App shell: sidebar with placeholder navigation, a top bar with global
 * server controls and the language switcher, and the content area. Only
 * Dashboard, console, logs, players and configuration are available; mods and
 * backups stay disabled until their milestones land.
 *
 * Mobile-first: below `lg` the sidebar is an off-canvas drawer behind a
 * hamburger button in the top bar; on `lg` and up it is the static
 * `w-56` column and the hamburger disappears.
 */
const NAV_ITEMS = [
    { key: 'dashboard', to: '/', active: true },
    { key: 'console', to: '/console', active: true },
    { key: 'logs', to: '/logs', active: true },
    { key: 'mods', to: '/mods', active: false },
    { key: 'players', to: '/players', active: true },
    { key: 'configuration', to: '/config', active: true },
    { key: 'backups', to: '/backups', active: false },
] as const

const SIDEBAR_ID = 'app-sidebar'

export function AppLayout() {
    const { t } = useTranslation()
    const [drawerOpen, setDrawerOpen] = useState(false)

    // Escape closes the drawer (matches ConfirmDialog's accessible basics).
    useEffect(() => {
        if (!drawerOpen) return
        function onKeyDown(event: globalThis.KeyboardEvent) {
            if (event.key === 'Escape') setDrawerOpen(false)
        }
        document.addEventListener('keydown', onKeyDown)
        return () => document.removeEventListener('keydown', onKeyDown)
    }, [drawerOpen])

    return (
        // The status WS is one shared socket per app; the provider lives
        // at the layout root so the global controls and any page-level
        // status displays consume the same stream.
        <StatusWsProvider>
            <div className="flex h-svh">
                {drawerOpen && (
                    // Scrim: click-through to close; hidden on desktop where the
                    // sidebar is a static column instead of a drawer.
                    <div
                        className="fixed inset-0 z-40 bg-black/40 lg:hidden"
                        onClick={() => setDrawerOpen(false)}
                    />
                )}
                <aside
                    id={SIDEBAR_ID}
                    className={cn(
                        // Off-canvas drawer below lg (invisible when closed, so
                        // it leaves tab order and screen readers alone; the
                        // visibility transition flips late enough to keep the
                        // slide-out). Static column on lg and up.
                        'fixed inset-y-0 left-0 z-50 flex w-64 flex-col border-r bg-surface transition-[transform,visibility] duration-200 lg:static lg:w-56 lg:translate-x-0 lg:visible',
                        drawerOpen
                            ? 'translate-x-0 visible'
                            : '-translate-x-full invisible'
                    )}
                >
                    <div className="flex h-16 items-center gap-2 border-b px-4">
                        <span className="text-lg font-semibold tracking-tight">
                            Engrenage
                        </span>
                    </div>
                    <nav className="flex flex-col gap-1 p-2">
                        {NAV_ITEMS.map((item) =>
                            item.active ? (
                                <NavLink
                                    key={item.to}
                                    to={item.to}
                                    end
                                    onClick={() => setDrawerOpen(false)}
                                    className={({
                                        isActive,
                                    }: {
                                        isActive: boolean
                                    }) =>
                                        cn(
                                            'rounded-md px-3 py-2 text-sm',
                                            isActive
                                                ? 'bg-accent/10 font-medium text-accent'
                                                : 'text-text-muted hover:bg-surface-hover hover:text-text'
                                        )
                                    }
                                >
                                    {t(`nav.${item.key}`)}
                                </NavLink>
                            ) : (
                                <span
                                    key={item.key}
                                    aria-disabled
                                    title={t('nav.comingLater')}
                                    className="cursor-not-allowed rounded-md px-3 py-2 text-sm text-text-muted/60"
                                >
                                    {t(`nav.${item.key}`)}
                                </span>
                            )
                        )}
                    </nav>
                    <div className="mt-auto border-t p-4">
                        <UserBox />
                        <p className="mt-2 text-xs text-text-muted">
                            v0.1.0-dev
                        </p>
                    </div>
                </aside>
                <div className="flex min-w-0 flex-1 flex-col">
                    <header className="flex h-16 items-center justify-between gap-2 border-b px-3 sm:px-4">
                        <div className="flex min-w-0 items-center gap-2">
                            {/* Hamburger only owns the top bar while the sidebar is
                            a drawer; on lg+ the static sidebar makes it noise. */}
                            <Button
                                variant="ghost"
                                size="sm"
                                onClick={() => setDrawerOpen(true)}
                                aria-label={t('nav.menuAria')}
                                aria-expanded={drawerOpen}
                                aria-controls={SIDEBAR_ID}
                                className="shrink-0 lg:hidden"
                            >
                                <FontAwesomeIcon
                                    icon={faBars}
                                    className="size-4"
                                    aria-hidden="true"
                                />
                            </Button>
                            <ServerControls />
                        </div>
                        <div className="shrink-0">
                            <LanguageSwitcher />
                        </div>
                    </header>
                    <main className="flex-1 overflow-auto p-4 sm:p-6">
                        <Outlet />
                    </main>
                </div>
            </div>
        </StatusWsProvider>
    )
}

function UserBox() {
    const { t } = useTranslation()
    const me = useMe()
    const navigate = useNavigate()
    const queryClient = useQueryClient()

    async function logout() {
        try {
            await apiPost(endpoints.auth.logout, {})
        } finally {
            await queryClient.invalidateQueries({ queryKey: ['me'] })
            navigate('/login', { replace: true })
        }
    }

    return (
        <div className="flex items-center justify-between gap-2">
            <span className="truncate text-sm" title={me.data?.username ?? ''}>
                {me.data?.username ?? '…'}
            </span>
            <Button
                variant="ghost"
                size="sm"
                onClick={logout}
                aria-label={t('nav.signOutAria')}
            >
                {t('nav.signOut')}
            </Button>
        </div>
    )
}
