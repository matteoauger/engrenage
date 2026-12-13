import type { PlayerInfo } from '../api/types'

export type BanRecordState =
    'not_banned' | 'active' | 'permanent' | 'expired' | 'unknown'

export function getBanRecordState(
    player: PlayerInfo,
    now = Date.now()
): BanRecordState {
    if (player.banStatus !== 'listed') return 'not_banned'
    if (!player.banEntry) return 'unknown'

    const untilDate = player.banEntry.untilDate?.trim()
    if (!untilDate) return 'permanent'

    const expiry = Date.parse(untilDate)
    if (Number.isNaN(expiry)) return 'unknown'

    const permanentThreshold = new Date(now)
    permanentThreshold.setUTCFullYear(permanentThreshold.getUTCFullYear() + 100)
    if (expiry > permanentThreshold.getTime()) return 'permanent'

    return expiry <= now ? 'expired' : 'active'
}
