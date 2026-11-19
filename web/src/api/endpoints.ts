/**
 * The single source of truth for backend endpoint paths, kept consistent
 * with the axum routes (see crates/engrenage/src/routes/). Callers never
 * build path strings by hand; parameterized endpoints are functions here
 * so URL-encoding happens in one place.
 */
export const endpoints = {
    health: '/health',
    auth: {
        me: '/api/auth/me',
        login: '/api/auth/login',
        logout: '/api/auth/logout',
        changePassword: '/api/auth/change-password',
    },
    server: {
        status: '/api/server/status',
        start: '/api/server/start',
        stop: '/api/server/stop',
        restart: '/api/server/restart',
        assignedVersion: '/api/server/version',
    },
    versions: {
        list: '/api/versions',
        download: (version: string) =>
            `/api/versions/${encodeURIComponent(version)}/download`,
    },
    settings: '/api/settings',
} as const
