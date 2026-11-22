import { lazy, Suspense } from 'react'
import { createBrowserRouter, RouterProvider } from 'react-router'

import { RequireAuth } from './components/auth/RequireAuth'
import { AppLayout } from './components/layout/AppLayout'
import { ChangePasswordPage } from './pages/ChangePasswordPage'
import { ConfigPage } from './pages/ConfigPage'
import { Dashboard } from './pages/Dashboard'
import { ErrorPage } from './pages/ErrorPage'
import { LoginPage } from './pages/LoginPage'
import { NotFound } from './pages/NotFound'

// Lazy: the console page pulls in @xterm/xterm (+ fit addon), by far the
// heaviest dependency in the app — keep it out of the main chunk so the
// login page and dashboard never download it.
const ConsolePage = lazy(() =>
    import('./pages/ConsolePage').then((m) => ({ default: m.ConsolePage }))
)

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
    { path: '/login', element: <LoginPage /> },
    { path: '/change-password', element: <ChangePasswordPage /> },
    {
        path: '/',
        element: (
            <RequireAuth>
                <AppLayout />
            </RequireAuth>
        ),
        errorElement: <ErrorPage />,
        children: [
            { index: true, element: <Dashboard /> },
            {
                path: 'console',
                element: (
                    // The chunk is local (self-hosted), so a null fallback is
                    // a blink at most.
                    <Suspense fallback={null}>
                        <ConsolePage />
                    </Suspense>
                ),
            },
            { path: 'config', element: <ConfigPage /> },
            { path: '*', element: <NotFound /> },
        ],
    },
])

export function Router() {
    return <RouterProvider router={router} />
}
