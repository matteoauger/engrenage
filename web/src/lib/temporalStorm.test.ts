import { describe, expect, it } from 'vitest'
import { isUpcomingStormImminent } from './temporalStorm'

describe('isUpcomingStormImminent', () => {
    it('includes 0.1 in-game days in the imminent range', () => {
        expect(isUpcomingStormImminent({ state: 'upcoming', days: 0.1 })).toBe(
            true
        )
        expect(isUpcomingStormImminent({ state: 'upcoming', days: 0 })).toBe(
            true
        )
    })

    it('does not round a later storm into the imminent range', () => {
        expect(
            isUpcomingStormImminent({ state: 'upcoming', days: 0.101 })
        ).toBe(false)
    })

    it('does not call an active storm imminent', () => {
        expect(isUpcomingStormImminent({ state: 'active', days: 0.1 })).toBe(
            false
        )
    })
})
