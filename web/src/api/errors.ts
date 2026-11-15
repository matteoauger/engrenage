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
}

/**
 * User-facing message for an API failure: the localized string for a known
 * code, the generic fallback for unknown codes (e.g. a newer backend code
 * this client build does not map yet) and non-ApiError throws.
 */
export function localizeApiError(t: TFunction, err: unknown): string {
    if (err instanceof ApiError && err.code && ERROR_KEY_BY_CODE[err.code]) {
        return t(ERROR_KEY_BY_CODE[err.code])
    }
    return t('errors.generic')
}
