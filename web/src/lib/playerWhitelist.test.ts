import { describe, expect, it } from 'vitest'

import type { PlayerInfo } from '../api/types'
import {
    getUnlistedPlayerSuggestions,
    isWhitelistNameDuplicate,
    snapshotHasWhitelistName,
} from './playerWhitelist'

function player(
    name: string | null,
    whitelistStatus: PlayerInfo['whitelistStatus'],
    playerId = name ?? 'unknown'
): PlayerInfo {
    return {
        playerId,
        name,
        roleCode: null,
        firstJoined: null,
        lastJoined: null,
        onlineStatus: 'unknown',
        whitelistStatus,
        whitelistEntry:
            whitelistStatus === 'listed'
                ? {
                      playerName: name,
                      untilDate: null,
                      reason: null,
                      issuedByPlayerName: null,
                  }
                : null,
        banStatus: 'not_listed',
        banEntry: null,
    }
}

describe('player whitelist helpers', () => {
    it('suggests unique named players who are not already listed', () => {
        expect(
            getUnlistedPlayerSuggestions([
                player('Beta', 'not_listed'),
                player('Alpha', 'not_listed'),
                player('alpha', 'not_listed', 'alpha-duplicate'),
                player('Listed', 'listed'),
                player(null, 'not_listed', 'uid-only'),
            ])
        ).toEqual(['Alpha', 'Beta'])
    })

    it('detects an already-listed name without regard to case or surrounding spaces', () => {
        expect(
            isWhitelistNameDuplicate('  ALPHA ', [
                player('Alpha', 'listed'),
                player('Beta', 'not_listed'),
            ])
        ).toBe(true)
    })

    it('confirms membership from the latest snapshot name or whitelist record name', () => {
        const renamedPlayer = {
            ...player('Current Name', 'listed'),
            whitelistEntry: {
                playerName: 'Former Name',
                untilDate: null,
                reason: null,
                issuedByPlayerName: null,
            },
        }

        expect(snapshotHasWhitelistName('Former Name', [renamedPlayer])).toBe(
            true
        )
    })
})
