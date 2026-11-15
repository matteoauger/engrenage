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

/** Response of `GET /api/versions`. */
export interface VersionsResponse {
    versions: VersionInfo[]
}

/** Response of `GET`/`PUT /api/server/version`. */
export interface AssignedVersionResponse {
    version: string | null
}
