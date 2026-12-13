import { describe, expect, it } from 'vitest'
import type { TFunction } from 'i18next'

import { ApiError } from './client'
import { localizeApiError, localizeKnownApiError } from './errors'
import en from '../i18n/locales/en.json'

// i18next key lookup stub: keys pass through, so assertions can compare
// against the translation-key path itself.
const t = ((key: string) => key) as unknown as TFunction

describe('localizeApiError', () => {
    it('maps a known code to its translation key', () => {
        expect(
            localizeApiError(t, new ApiError(409, 'busy', 'version_in_use'))
        ).toBe('errors.versionInUse')
        expect(
            localizeApiError(
                t,
                new ApiError(401, 'nope', 'authentication_required')
            )
        ).toBe('errors.authenticationRequired')
    })

    it('falls back to the generic message for unknown codes', () => {
        expect(
            localizeApiError(t, new ApiError(500, 'boom', 'not_a_real_code'))
        ).toBe('errors.generic')
    })

    it('falls back for an ApiError without a code', () => {
        expect(localizeApiError(t, new ApiError(500, 'boom'))).toBe(
            'errors.generic'
        )
    })

    it('falls back for non-ApiError throws', () => {
        expect(localizeApiError(t, new Error('boom'))).toBe('errors.generic')
        expect(localizeApiError(t, 'string throw')).toBe('errors.generic')
    })
})

describe('localizeKnownApiError', () => {
    it('returns the mapped string for a known code', () => {
        expect(
            localizeKnownApiError(
                t,
                new ApiError(409, 'busy', 'version_in_use')
            )
        ).toBe('errors.versionInUse')
    })

    it('returns undefined for unknown codes and non-ApiErrors', () => {
        expect(
            localizeKnownApiError(t, new ApiError(500, 'boom', 'internal'))
        ).toBeUndefined()
        expect(
            localizeKnownApiError(t, new ApiError(500, 'boom'))
        ).toBeUndefined()
        expect(localizeKnownApiError(t, new Error('boom'))).toBeUndefined()
    })
})

describe('error-code wiring', () => {
    // Every stable backend code (crates/engrenage/src/error.rs) must map to
    // a translation key that exists in the reference locale — a missing row
    // or locale entry would make the UI fall back to the generic message
    // (or render the raw key path).
    it('maps every backend code to a real en.json errors key', () => {
        const codes = [
            'invalid_credentials',
            'authentication_required',
            'password_too_short',
            'password_too_long',
            'password_too_common',
            'current_password_incorrect',
            'invalid_version',
            'download_already_running',
            'version_not_downloaded',
            'version_in_use',
            'server_port_in_use',
            'player_data_unavailable',
        ]

        for (const code of codes) {
            const key = localizeKnownApiError(t, new ApiError(400, 'x', code))
            expect(key, code).toBeDefined()
            expect(
                (en.errors as Record<string, string>)[key!.split('.')[1]],
                key
            ).toBeDefined()
        }
    })
})
