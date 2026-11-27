/** Typed shapes of the backend's JSON responses (camelCase, mirrored from
 *  the axum handlers). Kept hand-written and in sync with the routes —
 *  see the AGENTS.md note on the API client. */

/** One entry of `GET /api/versions`. */
export type VersionChannel = 'stable' | 'pre' | 'unstable'
export type VersionSource = 'feed' | 'manual'
export type VersionJobState = 'queued' | 'running' | 'done' | 'failed'

export interface VersionInfo {
    name: string
    channel: VersionChannel
    source: VersionSource
    discoveredAt: number
    /** Present once a download was ever requested for this version. */
    download?: DownloadInfo
    /** Present once an installation (extraction) was ever requested. */
    install?: InstallInfo
}

/** Download lifecycle details (`GET /api/versions/{version}/download`). */
export interface DownloadInfo {
    state: VersionJobState
    bytes: number | null
    sha256: string | null
    error: string | null
    startedAt: number | null
    finishedAt: number | null
    /** Whether the tarball file is on disk right now. */
    filePresent: boolean
}

/**
 * Installation lifecycle details (extraction of the tarball into the
 * runner folder), embedded in `VersionInfo`.
 */
export interface InstallInfo {
    state: VersionJobState
    error: string | null
    startedAt: number | null
    finishedAt: number | null
    /** Size of the extracted runner folder, recorded at extraction time. */
    bytes: number | null
    /** Whether the runner folder is on disk right now. */
    folderPresent: boolean
}

/** Response of `GET /api/versions`. */
export interface VersionsResponse {
    versions: VersionInfo[]
}

/** Response of `GET`/`PUT /api/server/version`. */
export interface AssignedVersionResponse {
    version: string | null
}

/** The server process lifecycle states (lowercase in the JSON). */
export type ServerState =
    'stopped' | 'starting' | 'running' | 'stopping' | 'failed' | 'unknown'

/** What the boot-time autostart did (per manager boot, memory-only). */
export type AutostartState =
    'not_attempted' | 'started' | 'skipped_no_version' | 'failed'

/** Response of `POST` on `/api/server/start|stop|restart` (the lifecycle
 *  actions). Status itself is WS-only — there is no HTTP status route. */
export interface ServerStatusResponse {
    state: ServerState
    assignedVersion: string | null
    pid: number | null
    /** Milliseconds since process start; `null` when not running. */
    uptimeMs: number | null
    /** Short technical failure detail (e.g. an exit status), when failed. */
    detail: string | null
    /** Boot-time autostart outcome (`not_attempted` = flag off or not yet run). */
    autostart: AutostartState
    /** Technical detail, present only when the autostart failed. */
    autostartMessage: string | null
}

/** Response of `GET`/`PATCH /api/settings`. */
export interface SettingsResponse {
    autostartGameserver: boolean
    serverPort: number
}
