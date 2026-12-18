import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { PlayerInfo } from '../../api/types'
import {
    PLAYER_ROLE_CODES,
    PLAYER_ROLE_PRIVILEGE_LEVELS,
    isPlayerRoleCode,
    type PlayerRoleCode,
} from '../../lib/playerRole'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SelectListbox } from '../ui/SelectListbox'
import { playerName } from './playerUtils'

export function PlayerRoleDialog({
    player,
    onClose,
    onSetRole,
}: {
    player: PlayerInfo | null
    onClose: () => void
    onSetRole: (player: PlayerInfo, roleCode: PlayerRoleCode) => void
}) {
    const { t } = useTranslation()
    const roleListId = useId()
    const [selectedRole, setSelectedRole] = useState<PlayerRoleCode>(() => {
        const currentRole = player?.roleCode?.trim().toLowerCase()
        return currentRole && isPlayerRoleCode(currentRole)
            ? currentRole
            : 'suplayer'
    })

    if (!player) return null

    const currentPlayer = player
    const name = playerName(currentPlayer)
    const currentRoleCode = currentPlayer.roleCode?.trim().toLowerCase()
    const roleOptions = PLAYER_ROLE_CODES.map((roleCode) => ({
        value: roleCode,
        content: (
            <span className="flex w-full min-w-0 items-center justify-between gap-3">
                <span className="truncate">
                    {t(`players.roleNames.${roleCode}`)}
                </span>
                <span className="shrink-0 font-mono text-xs text-text-muted">
                    {roleCode}
                </span>
            </span>
        ),
    }))

    function confirmRoleChange() {
        onSetRole(currentPlayer, selectedRole)
        onClose()
    }

    return (
        <ConfirmDialog
            open
            title={t('players.roleActions.changeRoleTitle', { name })}
            body={t('players.roleActions.changeRoleConfirmation')}
            confirmLabel={t('players.roleActions.confirmChangeRole')}
            cancelLabel={t('common.cancel')}
            confirmDisabled={selectedRole === currentRoleCode}
            onConfirm={confirmRoleChange}
            onCancel={onClose}
        >
            <div className="flex flex-col gap-2">
                <span className="text-sm font-medium">
                    {t('players.roleActions.selectRole')}
                </span>
                <SelectListbox
                    id={roleListId}
                    ariaLabel={t('players.roleActions.selectRole')}
                    value={selectedRole}
                    options={roleOptions}
                    onChange={setSelectedRole}
                    triggerClassName="flex w-full items-center justify-between gap-2 rounded-md border bg-bg px-3 py-2 text-sm outline-none hover:bg-surface-hover focus:border-accent"
                    listClassName="absolute z-20 mt-1 max-h-72 w-full overflow-y-auto rounded-md border bg-surface py-1 shadow-md"
                />
                <p className="text-xs text-text-muted">
                    {t(`players.roleDescriptions.${selectedRole}`)}
                </p>
                <p className="text-xs text-text-muted">
                    {t('players.roleActions.privilegeLevel', {
                        level: PLAYER_ROLE_PRIVILEGE_LEVELS[selectedRole],
                    })}
                </p>
            </div>
        </ConfirmDialog>
    )
}
