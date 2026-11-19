/** Typed shapes of the backend's JSON responses (camelCase, mirrored from
 *  the axum handlers). Kept hand-written and in sync with the routes —
 *  see the AGENTS.md note on the API client. */

/** One entry of `GET /api/versions`. */
export interface VersionInfo {
    name: string
    /** `stable` | `pre` | `unstable` */
    channel: string
    /** `feed` | `manual` */
    source: string
    discoveredAt: number
    /** Present once a download was ever requested for this version. */
    download?: DownloadInfo
    /** Present once an installation (extraction) was ever requested. */
    install?: InstallInfo
}

/** Download lifecycle details (`GET /api/versions/{version}/download`). */
export interface DownloadInfo {
    /** `queued` | `running` | `done` | `failed` */
    state: string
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
    /** `queued` | `running` | `done` | `failed` */
    state: string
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

/** Response of `GET`/`POST` on `/api/server/status|start|stop|restart`. */
export interface ServerStatusResponse {
    state: ServerState
    assignedVersion: string | null
    pid: number | null
    /** Milliseconds since process start; `null` when not running. */
    uptimeMs: number | null
    /** Short technical failure detail (e.g. an exit status), when failed. */
    detail: string | null
}

/** Response of `GET`/`PATCH /api/settings`. `serverPort` is present once
 *  the backend exposes the editable server port; until then the field is
 *  absent and the UI treats port editing as unsupported. */
export interface SettingsResponse {
    autostartGameserver: boolean
    serverPort?: number
}
