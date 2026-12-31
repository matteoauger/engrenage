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
        // Status is WS-only (see crates/engrenage/src/routes/mod.rs): the
        // HTTP status route was removed.
        start: '/api/server/start',
        stop: '/api/server/stop',
        restart: '/api/server/restart',
        assignedVersion: '/api/server/version',
        metrics: '/api/server/metrics',
        // WebSocket upgrades.
        wsStatus: '/api/server/ws/status',
        wsConsole: '/api/server/ws/console',
    },
    versions: {
        list: '/api/versions',
        download: (version: string) =>
            `/api/versions/${encodeURIComponent(version)}/download`,
    },
    mods: {
        deployment: '/api/mods/deployment',
        adoptionPreview: '/api/mods/deployment/adoption-preview',
        adopt: '/api/mods/deployment/adopt',
        deploymentPreview: '/api/mods/deployment/preview',
        deploymentApply: '/api/mods/deployment/apply',
        catalog: (
            version: string,
            q: string,
            compatibleOnly: boolean,
            sort: 'recent' | 'downloads',
            offset: number
        ) =>
            `/api/mods/catalog?${new URLSearchParams({ gameVersion: version, q, compatibleOnly: String(compatibleOnly), sort, offset: String(offset) })}`,
        detail: (id: number, version: string) =>
            `/api/mods/catalog/${id}?${new URLSearchParams({ gameVersion: version })}`,
        version: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}`,
        importSources: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/import-sources`,
        import: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/import`,
        check: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/check`,
        entries: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/entries`,
        upload: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/upload`,
        entry: (version: string, modId: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/entries/${encodeURIComponent(modId)}`,
        thumbnail: (version: string, modId: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/entries/${encodeURIComponent(modId)}/thumbnail`,
        update: (version: string, modId: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/entries/${encodeURIComponent(modId)}/update`,
        updateAll: (version: string) =>
            `/api/mods/versions/${encodeURIComponent(version)}/update-all`,
        operation: (id: string) =>
            `/api/mods/operations/${encodeURIComponent(id)}`,
    },
    players: {
        list: '/api/players',
        whitelist: '/api/players/whitelist',
        whitelistMode: '/api/players/whitelist/mode',
        whitelistPlayer: (playerId: string) =>
            `/api/players/whitelist/${encodeURIComponent(playerId)}`,
        kickPlayer: (playerId: string) =>
            `/api/players/${encodeURIComponent(playerId)}/kick`,
        banPlayer: (playerId: string) =>
            `/api/players/${encodeURIComponent(playerId)}/ban`,
        playerRole: (playerId: string) =>
            `/api/players/${encodeURIComponent(playerId)}/role`,
    },
    settings: '/api/settings',
    logs: {
        files: '/api/logs/files',
        entries: '/api/logs/entries',
    },
} as const
