import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { BanPreset, PlayerInfo } from '../../api/types'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SelectListbox } from '../ui/SelectListbox'
import { TextField } from '../ui/form/TextField'
import { playerName } from './playerUtils'

export type ModerationDialogAction =
    { kind: 'kick'; player: PlayerInfo } | { kind: 'ban'; player: PlayerInfo }

export function PlayerModerationDialog({
    action,
    onClose,
    onKick,
    onBan,
}: {
    action: ModerationDialogAction | null
    onClose: () => void
    onKick: (player: PlayerInfo, reason?: string) => void
    onBan: (player: PlayerInfo, preset: BanPreset, reason?: string) => void
}) {
    const { t } = useTranslation()
    const [preset, setPreset] = useState<BanPreset>('one_hour')
    const [reason, setReason] = useState('')
    const presetId = useId()

    if (!action) return null

    const currentAction = action
    const isKick = currentAction.kind === 'kick'
    const requiresBanReason = !isKick && preset !== 'permanent'
    const showReason = isKick || requiresBanReason
    const name = playerName(currentAction.player)
    const presets: { value: BanPreset; label: string }[] = [
        { value: 'one_hour', label: t('players.moderation.oneHour') },
        { value: 'one_day', label: t('players.moderation.oneDay') },
        { value: 'seven_days', label: t('players.moderation.sevenDays') },
        { value: 'thirty_days', label: t('players.moderation.thirtyDays') },
        { value: 'permanent', label: t('players.moderation.permanent') },
    ]

    function confirmAction() {
        const cleanedReason = reason.trim() || undefined
        if (currentAction.kind === 'kick') {
            onKick(currentAction.player, cleanedReason)
        } else {
            onBan(currentAction.player, preset, cleanedReason)
        }
        onClose()
    }

    return (
        <ConfirmDialog
            open
            title={t(
                currentAction.kind === 'kick'
                    ? 'players.moderation.kickTitle'
                    : 'players.moderation.banTitle',
                { name }
            )}
            body={t(
                currentAction.kind === 'kick'
                    ? 'players.moderation.kickConfirmation'
                    : 'players.moderation.banConfirmation',
                { name }
            )}
            confirmLabel={t(
                currentAction.kind === 'kick'
                    ? 'players.moderation.confirmKick'
                    : 'players.moderation.confirmBan'
            )}
            cancelLabel={t('common.cancel')}
            tone="danger"
            confirmDisabled={requiresBanReason && !reason.trim()}
            onConfirm={confirmAction}
            onCancel={onClose}
        >
            {!isKick && (
                <div className="flex flex-col gap-1">
                    <span className="text-sm font-medium">
                        {t('players.moderation.duration')}
                    </span>
                    <SelectListbox
                        id={presetId}
                        ariaLabel={t('players.moderation.duration')}
                        value={preset}
                        options={presets.map((option) => ({
                            value: option.value,
                            content: option.label,
                        }))}
                        onChange={(nextPreset) => {
                            setPreset(nextPreset)
                            if (nextPreset === 'permanent') setReason('')
                        }}
                        triggerClassName="flex w-full items-center justify-between gap-2 rounded-md border bg-bg px-3 py-2 text-sm outline-none hover:bg-surface-hover focus:border-accent"
                        listClassName="absolute z-20 mt-1 w-full overflow-hidden rounded-md border bg-surface py-1 shadow-md"
                    />
                </div>
            )}
            {showReason && (
                <TextField
                    label={t(
                        isKick
                            ? 'players.moderation.reasonOptional'
                            : 'players.moderation.reasonRequired'
                    )}
                    placeholder={t('players.moderation.reasonPlaceholder')}
                    value={reason}
                    required={requiresBanReason}
                    onChange={(event) => setReason(event.currentTarget.value)}
                />
            )}
        </ConfirmDialog>
    )
}
