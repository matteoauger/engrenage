import { describe, expect, it } from 'vitest'

import {
    COMPATIBILITY_MAX_AGE_SECONDS,
    isCompatibilityStale,
} from './compatibilityFreshness'

describe('isCompatibilityStale', () => {
    it('treats a missing or explicitly stale check as stale', () => {
        expect(isCompatibilityStale(undefined, 1000)).toBe(true)
        expect(
            isCompatibilityStale(
                {
                    check: { checkedAt: 1000, stale: true, entries: {} },
                },
                1000
            )
        ).toBe(true)
    })

    it('uses the 15-minute age boundary', () => {
        const manifest = {
            check: { checkedAt: 1000, stale: false, entries: {} },
        }

        expect(
            isCompatibilityStale(manifest, 1000 + COMPATIBILITY_MAX_AGE_SECONDS)
        ).toBe(false)
        expect(
            isCompatibilityStale(manifest, 1001 + COMPATIBILITY_MAX_AGE_SECONDS)
        ).toBe(true)
    })

    it('treats an unavailable compatibility service as stale', () => {
        expect(
            isCompatibilityStale(
                {
                    check: { checkedAt: 1000, entries: {} },
                    checkUnavailable: true,
                },
                1000
            )
        ).toBe(true)
    })
})
