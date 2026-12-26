import type { TFunction } from 'i18next'

import { ApiError } from './client'

/**
 * Backend error-code → translation-key mapping. The backend sends a stable
 * snake_case `code` next to the English message; the message is HTTP
 * transport only and is never shown to users. Keys stay camelCase in the
 * locale files, so this table is the single coupling point — when the
 * backend grows a new ErrorCode, add its row here and the locale entries.
 */
const ERROR_KEY_BY_CODE: Record<string, string> = {
    invalid_credentials: 'errors.invalidCredentials',
    authentication_required: 'errors.authenticationRequired',
    password_too_short: 'errors.passwordTooShort',
    password_too_long: 'errors.passwordTooLong',
    password_too_common: 'errors.passwordTooCommon',
    current_password_incorrect: 'errors.currentPasswordIncorrect',
    invalid_version: 'errors.invalidVersion',
    download_already_running: 'errors.downloadAlreadyRunning',
    install_already_running: 'errors.installAlreadyRunning',
    version_not_downloaded: 'errors.versionNotDownloaded',
    version_not_installed: 'errors.versionNotInstalled',
    version_in_use: 'errors.versionInUse',
    mods_not_applied: 'errors.modsNotApplied',
    server_running: 'errors.serverRunning',
    server_not_running: 'errors.serverNotRunning',
    server_not_configured: 'errors.serverNotConfigured',
    server_port_in_use: 'errors.serverPortInUse',
    player_data_unavailable: 'errors.playerDataUnavailable',
    no_compatible_release: 'errors.noCompatibleRelease',
    already_added: 'errors.alreadyAdded',
    download_failed: 'errors.downloadFailed',
    invalid_archive: 'errors.invalidArchive',
    revision_conflict: 'errors.revisionConflict',
}

/**
 * Localized message for an API failure when its code is known; `undefined`
 * for unknown codes (e.g. a newer backend code this client build does not
 * map yet) and non-ApiError throws. Use as the detail line of a toast or
 * form error whose generic title already covers the unknown case — never
 * render `ApiError.message` (raw backend English) directly.
 */
export function localizeKnownApiError(
    t: TFunction,
    err: unknown
): string | undefined {
    if (err instanceof ApiError && err.code && ERROR_KEY_BY_CODE[err.code]) {
        return t(ERROR_KEY_BY_CODE[err.code])
    }
    return undefined
}

/**
 * User-facing message for an API failure: the localized string for a known
 * code, the generic fallback otherwise. Prefer `localizeKnownApiError` in
 * contexts that already show a generic title.
 */
export function localizeApiError(t: TFunction, err: unknown): string {
    return localizeKnownApiError(t, err) ?? t('errors.generic')
}
