import type { PlayerInfo } from '../../api/types'

export function playerName(player: PlayerInfo): string {
    return player.name?.trim() || player.playerId
}

export function whitelistTargetName(player: PlayerInfo): string | null {
    return (
        player.name?.trim() || player.whitelistEntry?.playerName?.trim() || null
    )
}
