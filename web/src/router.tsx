import { lazy, Suspense } from 'react'
import { createBrowserRouter, RouterProvider } from 'react-router'
import { useTranslation } from 'react-i18next'

import { RequireAuth } from './components/auth/RequireAuth'
import { AppLayout } from './components/layout/AppLayout'
import { ErrorPage } from './pages/ErrorPage'
import { NotFound } from './pages/NotFound'

// Keep route-specific UI and its dependencies out of the entry chunk.
const LoginPage = lazy(() =>
    import('./pages/LoginPage').then((m) => ({ default: m.LoginPage }))
)
const ChangePasswordPage = lazy(() =>
    import('./pages/ChangePasswordPage').then((m) => ({
        default: m.ChangePasswordPage,
    }))
)
const Dashboard = lazy(() =>
    import('./pages/Dashboard').then((m) => ({ default: m.Dashboard }))
)
const ConfigPage = lazy(() =>
    import('./pages/ConfigPage').then((m) => ({ default: m.ConfigPage }))
)
const PlayersPage = lazy(() =>
    import('./pages/PlayersPage').then((m) => ({ default: m.PlayersPage }))
)
// The console additionally pulls in @xterm/xterm and its fit addon.
const ConsolePage = lazy(() =>
    import('./pages/ConsolePage').then((m) => ({ default: m.ConsolePage }))
)
const LogsPage = lazy(() =>
    import('./pages/LogsPage').then((m) => ({ default: m.LogsPage }))
)
const ModsPage = lazy(() =>
    import('./pages/ModsPage').then((m) => ({ default: m.ModsPage }))
)

function RouteLoadingFallback() {
    const { t } = useTranslation()
    return (
        <div
            role="status"
            className="flex h-full min-h-0 items-center justify-center text-sm text-text-muted"
        >
            {t('common.loading')}
        </div>
    )
}

/**
 * Route table.
 *
 * Auth semantics:
 *   - /login and /change-password are standalone full-page routes
 *   - everything under / sits behind <RequireAuth> (which redirects to
 *     /login and enforces the forced password change)
 *   - render/router error → root errorElement (full page)
 */
const router = createBrowserRouter([
    {
        path: '/login',
        element: (
            <Suspense fallback={<RouteLoadingFallback />}>
                <LoginPage />
            </Suspense>
        ),
    },
    {
        path: '/change-password',
        element: (
            <Suspense fallback={<RouteLoadingFallback />}>
                <ChangePasswordPage />
            </Suspense>
        ),
    },
    {
        path: '/',
        element: (
            <RequireAuth>
                <AppLayout />
            </RequireAuth>
        ),
        errorElement: <ErrorPage />,
        children: [
            {
                index: true,
                element: (
                    <Suspense fallback={<RouteLoadingFallback />}>
                        <Dashboard />
                    </Suspense>
                ),
            },
            {
                path: 'console',
                element: (
                    <Suspense fallback={<RouteLoadingFallback />}>
                        <ConsolePage />
                    </Suspense>
                ),
            },
            {
                path: 'logs',
                element: (
                    <Suspense fallback={<RouteLoadingFallback />}>
                        <LogsPage />
                    </Suspense>
                ),
            },
            {
                path: 'config',
                element: (
                    <Suspense fallback={<RouteLoadingFallback />}>
                        <ConfigPage />
                    </Suspense>
                ),
            },
            {
                path: 'mods',
                element: (
                    <Suspense fallback={<RouteLoadingFallback />}>
                        <ModsPage />
                    </Suspense>
                ),
            },
            {
                path: 'players',
                element: (
                    <Suspense fallback={<RouteLoadingFallback />}>
                        <PlayersPage />
                    </Suspense>
                ),
            },
            { path: '*', element: <NotFound /> },
        ],
    },
])

export function Router() {
    return <RouterProvider router={router} />
}
