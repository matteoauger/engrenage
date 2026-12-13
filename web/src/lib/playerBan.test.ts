import { describe, expect, it } from 'vitest'

import type { PlayerInfo } from '../api/types'
import { getBanRecordState } from './playerBan'

function player(
    banStatus: PlayerInfo['banStatus'],
    untilDate: string | null = null
): PlayerInfo {
    return {
        playerId: 'player-id',
        name: 'Player',
        roleCode: null,
        firstJoined: null,
        lastJoined: null,
        onlineStatus: 'offline',
        whitelistStatus: 'not_listed',
        whitelistEntry: null,
        banStatus,
        banEntry:
            banStatus === 'listed'
                ? {
                      playerName: 'Player',
                      untilDate,
                      reason: null,
                      issuedByPlayerName: null,
                  }
                : null,
    }
}

describe('getBanRecordState', () => {
    it('returns not_banned when no ban record exists', () => {
        expect(getBanRecordState(player('not_listed'))).toBe('not_banned')
    })

    it('treats a listed record without an expiry as permanent', () => {
        expect(getBanRecordState(player('listed'))).toBe('permanent')
    })

    it('distinguishes future and expired ban records', () => {
        const now = Date.UTC(2026, 11, 8)

        expect(
            getBanRecordState(player('listed', '2027-01-01T00:00:00Z'), now)
        ).toBe('active')
        expect(
            getBanRecordState(player('listed', '2026-01-01T00:00:00Z'), now)
        ).toBe('expired')
    })

    it('treats expiries more than 100 years away as permanent', () => {
        const now = Date.UTC(2026, 11, 8)

        expect(
            getBanRecordState(player('listed', '2126-12-08T00:00:00Z'), now)
        ).toBe('active')
        expect(
            getBanRecordState(player('listed', '2126-12-09T00:00:00Z'), now)
        ).toBe('permanent')
        expect(
            getBanRecordState(player('listed', '3026-12-08T00:00:00Z'), now)
        ).toBe('permanent')
    })

    it('keeps an unparseable expiry as unknown', () => {
        expect(getBanRecordState(player('listed', 'not-a-date'))).toBe(
            'unknown'
        )
    })
})
