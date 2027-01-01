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

export interface ModRelease {
    releaseId: number
    modId: string
    version: string
    fileName: string
    compatibleGameVersions: string[]
}

export interface CatalogMod {
    modDbId: number
    name: string
    summary: string
    thumbnail: string | null
    side: string
    selectedRelease: ModRelease | null
}

export interface ModCatalogResponse {
    versionSupported: boolean
    items: CatalogMod[]
    nextOffset: number | null
}

export interface ModDetail {
    modDbId: number
    assetId: number | null
    name: string
    description: string
    descriptionHtml?: string
    side: string
    thumbnail: string | null
    releases: ModRelease[]
}

export interface StagedMod {
    modId: string
    name: string
    source: string
    modDbId?: number
    releaseId?: number
    version: string
    fileName: string
    sha256: string
    sizeBytes: number
    side: string
    dependencies: Record<string, string>
    compatibleGameVersions: string[]
    thumbnailFileName?: string | null
    integrityIssue?: 'missing_archive' | 'invalid_archive' | null
}

export type ModCompatibilityIssue =
    | { kind: 'client_only' | 'invalid_archive' | 'retracted' | 'withdrawn' }
    | { kind: 'game_constraint'; minimum: string }
    | { kind: 'unknown_constraint'; id: string; minimum: string }
    | { kind: 'missing_dependency'; modId: string }
    | { kind: 'dependency_version'; modId: string; minimum: string }

export interface ModManifest {
    schemaVersion: number
    gameVersion: string
    revision: number
    mods: StagedMod[]
    check?: {
        checkedAt: number
        stale?: boolean
        entries: Record<
            string,
            {
                status:
                    | 'compatible'
                    | 'update_available'
                    | 'update_required'
                    | 'no_compatible_release'
                    | 'needs_attention'
                    | 'unknown'
                candidate: ModRelease | null
                issues: ModCompatibilityIssue[]
            }
        >
    } | null
    checkUnavailable?: boolean
}

export interface ModOperation {
    id: string
    gameVersion: string
    state: 'queued' | 'running' | 'done' | 'failed'
    bytes: number
    error: string | null
    archiveResult?: ArchiveBatchResult
}

export type ArchiveFailureReason =
    | 'invalid_archive'
    | 'client_only'
    | 'missing_mod_info'
    | 'invalid_metadata'
    | 'duplicate_mod_id'
    | 'duplicate_file_name'
    | 'invalid_file_name'
    | 'already_present'
    | 'integrity_mismatch'
    | 'missing_thumbnail'
    | 'unsupported_file'
    | 'too_large'

export interface ArchiveFailure {
    fileName: string
    modId: string | null
    reason: ArchiveFailureReason
}

export interface ArchiveBatchResult {
    processed: number
    imported: number
    skipped: number
    failures: ArchiveFailure[]
}

export interface AdoptionResult {
    manifest: ModManifest
    archiveResult: ArchiveBatchResult
}

export interface ModImportSources {
    sources: { version: string; revision: number; modCount: number }[]
}

export interface AppliedMod {
    modId: string
    version: string
    fileName: string
    sha256: string
}

export interface AppliedDeployment {
    schemaVersion: number
    gameVersion: string
    revision: number
    mods: AppliedMod[]
    operationId: string
    appliedAt: number
}

export interface DeploymentStatus {
    activeVersion: string | null
    applied: AppliedDeployment | null
    liveState: 'empty' | 'unmanaged' | 'clean' | 'drift' | 'unsupported'
}

export interface AdoptionMod {
    modId: string
    name: string
    version: string
    fileName: string
    sha256: string
    sizeBytes: number
}

export interface AdoptionConflict {
    modId: string
    live: AdoptionMod
    staged: StagedMod
}

export interface AdoptionPreview {
    activeVersion: string | null
    expectedTargetRevision: number
    liveFingerprint: string
    liveMods: AdoptionMod[]
    conflicts: AdoptionConflict[]
    unsupported: string[]
    serverRunning: boolean
}

export interface AdoptionDecision {
    modId: string
    choice: 'keep_staged' | 'use_live'
}

export interface DeploymentPreview {
    targetVersion: string
    expectedRevision: number
    token: string
    added: AppliedMod[]
    updated: AppliedMod[]
    removed: AppliedMod[]
    blockers: string[]
    unknown: string[]
    warnings: string[]
    serverRunning: boolean
}

/** Player-data snapshot returned by `GET /api/players`. */
export interface PlayersResponse {
    players: PlayerInfo[]
    /** `null` when the game config does not expose a recognized mode. */
    whitelistEnabled: boolean | null
}

export interface PlayerCommandResponse {
    accepted: true
}

export type BanPreset =
    'one_hour' | 'one_day' | 'seven_days' | 'thirty_days' | 'permanent'

export type PlayerOnlineStatus = 'unknown' | 'online' | 'offline'
export type PlayerListStatus = 'listed' | 'not_listed'

/** One player known through player data, whitelist, or ban records. */
export interface PlayerInfo {
    playerId: string
    name: string | null
    roleCode: string | null
    /** Vintage Story's localized date string; display as supplied. */
    firstJoined: string | null
    /** Vintage Story's localized date string; display as supplied. */
    lastJoined: string | null
    /** Populated by the later console-event presence module. */
    onlineStatus: PlayerOnlineStatus
    whitelistStatus: PlayerListStatus
    whitelistEntry: PlayerListEntry | null
    banStatus: PlayerListStatus
    banEntry: PlayerListEntry | null
}

/** Source fields retained from a game-managed whitelist or ban record. */
export interface PlayerListEntry {
    playerName: string | null
    untilDate: string | null
    reason: string | null
    issuedByPlayerName: string | null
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
    /** True when a live process has exceeded the startup warning threshold. */
    startupWarning: boolean
    /** Boot-time autostart outcome (`not_attempted` = flag off or not yet run). */
    autostart: AutostartState
    /** Technical detail, present only when the autostart failed. */
    autostartMessage: string | null
}

/** Cached process and player measurements for the dashboard. */
export interface ServerMetricsResponse {
    process: {
        /** Percent of one logical CPU core; may exceed 100. */
        cpuPercent: number | null
        /** Effective number of logical CPU cores available to the process. */
        cpuCapacityCores: number | null
        /** Resident set size, in bytes. */
        residentBytes: number
        /** Host RAM, capped by the process's cgroup v2 memory limit if set. */
        memoryCapacityBytes: number | null
        observedAtMs: number
    } | null
    playersOnline: number | null
    playersObservedAtMs: number | null
    gameTime: ObservedMetric<string> | null
    temporalStorm: ObservedMetric<
        { state: 'upcoming'; days: number } | { state: 'active'; days: number }
    > | null
    worldMode: ObservedMetric<'survival' | 'creative'> | null
}

export interface ObservedMetric<T> {
    value: T
    observedAtMs: number
}

/** Response of `GET`/`PATCH /api/settings`. */
export interface SettingsResponse {
    autostartGameserver: boolean
    serverPort: number
    logRetentionMonths: number
}

export interface LogFileInfo {
    path: string
    name: string
    bytes: number
    indexedBytes: number
}

export interface LogFilesResponse {
    files: LogFileInfo[]
    sources: string[]
    totalBytes: number
    indexingComplete: boolean
}

export interface LogEntry {
    id: number
    timestamp: string
    level: 'error' | 'warning' | 'info' | 'debug'
    source: string
    file: string
    message: string
    raw: string
    truncated: boolean
}

export interface LogEntriesResponse {
    entries: LogEntry[]
    nextTimestamp: string | null
    nextId: number | null
    snapshotId: number
    totalBytes: number
    indexingComplete: boolean
}
