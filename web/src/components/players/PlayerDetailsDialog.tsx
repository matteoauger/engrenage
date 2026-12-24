import { useTranslation } from 'react-i18next'

import type { PlayerInfo } from '../../api/types'
import { Dialog } from '../ui/Dialog'
import { playerName } from './playerUtils'

export function PlayerDetailsDialog({
    player,
    onClose,
}: {
    player: PlayerInfo | null
    onClose: () => void
}) {
    const { t } = useTranslation()

    if (!player) return null

    return (
        <Dialog
            open
            title={playerName(player)}
            closeLabel={t('players.closeDetails')}
            onClose={onClose}
            size="md"
        >
            <dl className="grid gap-4 text-sm">
                {player.banEntry && (
                    <>
                        <div>
                            <dt className="text-xs font-medium text-text-muted">
                                {t('players.moderation.banReason')}
                            </dt>
                            <dd className="mt-1 break-words">
                                {player.banEntry.reason?.trim() ||
                                    t('players.moderation.noReason')}
                            </dd>
                        </div>
                        <div>
                            <dt className="text-xs font-medium text-text-muted">
                                {t('players.moderation.issuedBy')}
                            </dt>
                            <dd className="mt-1 break-words">
                                {player.banEntry.issuedByPlayerName?.trim() ||
                                    t('players.unknownValue')}
                            </dd>
                        </div>
                    </>
                )}
                <div>
                    <dt className="text-xs font-medium text-text-muted">
                        {t('players.playerId')}
                    </dt>
                    <dd className="mt-1 break-all font-mono text-xs">
                        {player.playerId}
                    </dd>
                </div>
            </dl>
        </Dialog>
    )
}
