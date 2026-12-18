import { describe, expect, it } from 'vitest'

import type { PlayerInfo } from '../api/types'
import {
    applyConsoleSuggestion,
    getConsoleCommandInfo,
    getConsoleSuggestions,
} from './consoleAutocomplete'

function player(
    name: string,
    onlineStatus: PlayerInfo['onlineStatus'],
    banStatus: PlayerInfo['banStatus'] = 'not_listed',
    roleCode: string | null = null
): PlayerInfo {
    return {
        playerId: name.toLowerCase().replaceAll(' ', '-'),
        name,
        roleCode,
        firstJoined: null,
        lastJoined: null,
        onlineStatus,
        whitelistStatus: 'not_listed',
        whitelistEntry: null,
        banStatus,
        banEntry:
            banStatus === 'listed'
                ? {
                      playerName: name,
                      untilDate: null,
                      reason: null,
                      issuedByPlayerName: null,
                  }
                : null,
    }
}

describe('console command autocomplete', () => {
    it('matches top-level commands and exposes their syntax and descriptions', () => {
        const suggestions = getConsoleSuggestions('/wea', 4)

        expect(suggestions).toHaveLength(1)
        expect(suggestions[0]).toMatchObject({
            value: '/weather',
            detail: '',
            description: 'Show or set current weather info.',
            appendSpace: true,
        })
    })

    it('only treats slash-prefixed input as commands', () => {
        expect(getConsoleSuggestions('', 0)).toEqual([])
        expect(getConsoleSuggestions('server announcement', 4)).toEqual([])
        expect(getConsoleCommandInfo('weather now')).toBeUndefined()
        expect(getConsoleSuggestions('/', 1).length).toBeGreaterThan(0)
    })

    it('keeps command syntax available while completing arguments', () => {
        expect(getConsoleCommandInfo('/weather setw')).toMatchObject({
            syntax: '/weather',
            description: 'Show or set current weather info.',
        })
    })

    it('suggests nested presets from the current argument context', () => {
        const suggestions = getConsoleSuggestions('/weather setw st', 16)

        expect(suggestions.map(({ value }) => value)).toEqual([
            'still',
            'storm',
            'strongbreeze',
        ])
    })

    it('uses the story-location choices from the server help syntax', () => {
        expect(
            getConsoleSuggestions('/tpstoryloc la', 14).map(
                ({ value }) => value
            )
        ).toEqual(['lazaret'])
    })

    it('filters player completions to online players when the command requires it', () => {
        const players = [
            player('Alice', 'online'),
            player('Alan', 'offline'),
            player('Alba', 'unknown'),
        ]

        expect(
            getConsoleSuggestions('/kick al', 8, players).map(
                ({ value }) => value
            )
        ).toEqual(['Alice'])

        expect(
            getConsoleSuggestions('/ban al', 7, players).map(
                ({ value }) => value
            )
        ).toEqual(['Alan', 'Alba', 'Alice'])
    })

    it('offers known banned players for unban and dynamic role codes', () => {
        const players = [
            player('BannedOne', 'offline', 'listed', 'customrole'),
            player('Other', 'online', 'not_listed', 'admin'),
        ]

        expect(
            getConsoleSuggestions('/unban ban', 10, players).map(
                ({ value }) => value
            )
        ).toEqual(['BannedOne'])

        expect(
            getConsoleSuggestions('/role cus', 9, players).map(
                ({ value }) => value
            )
        ).toEqual(['customrole'])
    })

    it('quotes player names with spaces and appends a separator', () => {
        const suggestion = getConsoleSuggestions('/kick Ja', 8, [
            player('Jane Doe', 'online'),
        ])[0]

        expect(applyConsoleSuggestion('/kick Ja', suggestion)).toEqual({
            value: '/kick "Jane Doe" ',
            caret: 17,
        })
    })

    it('replaces only the active token and preserves later arguments', () => {
        const input = '/tp Al target'
        const suggestion = getConsoleSuggestions(input, 6, [
            player('Alice', 'online'),
        ])[0]

        expect(applyConsoleSuggestion(input, suggestion).value).toBe(
            '/tp Alice target'
        )
    })

    it('completes command names without losing an existing suffix', () => {
        const input = '/wea rest'
        const suggestion = getConsoleSuggestions(input, 4)[0]

        expect(applyConsoleSuggestion(input, suggestion).value).toBe(
            '/weather rest'
        )
    })
})
