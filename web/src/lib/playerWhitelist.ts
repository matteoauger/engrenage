import type { PlayerInfo } from '../api/types'

export type WhitelistActionKind = 'add' | 'remove' | 'mode'

function normalizedName(name: string): string {
    return name.trim().toLocaleLowerCase()
}

function knownNames(player: PlayerInfo): string[] {
    return [player.name, player.whitelistEntry?.playerName].filter(
        (name): name is string => Boolean(name?.trim())
    )
}

export function getUnlistedPlayerSuggestions(
    players: readonly PlayerInfo[]
): string[] {
    const suggestions = new Map<string, string>()

    for (const player of players) {
        if (player.whitelistStatus === 'listed') continue
        const name = player.name?.trim()
        if (!name) continue
        const key = normalizedName(name)
        if (!suggestions.has(key)) suggestions.set(key, name)
    }

    return [...suggestions.values()].sort((left, right) =>
        left.localeCompare(right, undefined, { sensitivity: 'base' })
    )
}

export function isWhitelistNameDuplicate(
    name: string,
    players: readonly PlayerInfo[]
): boolean {
    const target = normalizedName(name)
    if (!target) return false

    return players.some(
        (player) =>
            player.whitelistStatus === 'listed' &&
            knownNames(player).some(
                (knownName) => normalizedName(knownName) === target
            )
    )
}

export function snapshotHasWhitelistName(
    name: string,
    players: readonly PlayerInfo[]
): boolean {
    const target = normalizedName(name)
    return Boolean(
        target &&
        players.some(
            (player) =>
                player.whitelistStatus === 'listed' &&
                knownNames(player).some(
                    (knownName) => normalizedName(knownName) === target
                )
        )
    )
}
