import { useEffect, useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faXmark } from '@fortawesome/free-solid-svg-icons'

import type { PlayerInfo } from '../../api/types'
import { Button } from '../ui/Button'
import { Title } from '../ui/Title'
import { playerName } from './playerUtils'

export function PlayerDetailsDialog({
    player,
    onClose,
}: {
    player: PlayerInfo | null
    onClose: () => void
}) {
    const { t } = useTranslation()
    const dialogRef = useRef<HTMLDialogElement>(null)

    useEffect(() => {
        const dialog = dialogRef.current
        if (!dialog || !player) return

        if (!dialog.open) dialog.showModal()
        return () => {
            if (dialog.open) dialog.close()
        }
    }, [player])

    if (!player) return null

    return (
        <dialog
            ref={dialogRef}
            aria-labelledby="player-details-title"
            className="m-auto max-h-[calc(100dvh-2rem)] w-[calc(100%-2rem)] max-w-md overflow-y-auto rounded-lg border bg-surface p-0 text-text shadow-xl backdrop:bg-black/50"
            onCancel={(event) => {
                event.preventDefault()
                onClose()
            }}
            onClick={(event) => {
                if (event.target === event.currentTarget) onClose()
            }}
        >
            <div className="flex items-start justify-between gap-4 border-b p-4">
                <div className="min-w-0">
                    <Title
                        level="h2"
                        id="player-details-title"
                        className="truncate text-lg font-semibold"
                    >
                        {playerName(player)}
                    </Title>
                </div>
                <Button
                    variant="ghost"
                    size="sm"
                    onClick={onClose}
                    aria-label={t('players.closeDetails')}
                    className="size-8 shrink-0 p-0"
                >
                    <FontAwesomeIcon icon={faXmark} aria-hidden="true" />
                </Button>
            </div>
            <dl className="grid gap-4 p-4 text-sm">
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
        </dialog>
    )
}
