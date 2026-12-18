import { useId, useMemo, useState } from 'react'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faSpinner } from '@fortawesome/free-solid-svg-icons'
import { useTranslation } from 'react-i18next'

import type { PlayerInfo } from '../../api/types'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Panel'
import { Form } from '../ui/form/Form'
import { TextField } from '../ui/form/TextField'
import { ToggleField } from '../ui/form/ToggleField'
import {
    getUnlistedPlayerSuggestions,
    isWhitelistNameDuplicate,
} from '../../lib/playerWhitelist'
import type { PlayerActionKind } from '../../lib/playerActions'

export function WhitelistManagementPanel({
    players,
    whitelistEnabled,
    canManage,
    serverAvailable,
    pendingAction,
    onAddPlayer,
    onSetWhitelistEnabled,
}: {
    players: PlayerInfo[]
    whitelistEnabled: boolean | null
    canManage: boolean
    serverAvailable: boolean
    pendingAction: PlayerActionKind | null
    onAddPlayer: (name: string) => Promise<boolean>
    onSetWhitelistEnabled: (enabled: boolean) => void
}) {
    const { t } = useTranslation()
    const [newPlayerName, setNewPlayerName] = useState('')
    const suggestionsId = useId()
    const titleId = useId()
    const suggestions = useMemo(
        () => getUnlistedPlayerSuggestions(players),
        [players]
    )
    const duplicate = isWhitelistNameDuplicate(newPlayerName, players)

    async function handleAddPlayer() {
        if (!canManage || duplicate) return

        if (await onAddPlayer(newPlayerName)) setNewPlayerName('')
    }

    return (
        <section aria-labelledby={titleId}>
            <Panel
                title={t('players.whitelist.title')}
                titleId={titleId}
                titleLevel="h2"
            >
                <div className="flex max-w-md flex-col gap-4">
                    <ToggleField
                        label={t('players.whitelist.enableLabel')}
                        description={
                            whitelistEnabled === null
                                ? t('players.whitelist.modeUnknown')
                                : undefined
                        }
                        checked={whitelistEnabled}
                        onChange={onSetWhitelistEnabled}
                        disabled={!canManage}
                        saving={pendingAction === 'mode'}
                    />

                    <Form
                        onSubmit={handleAddPlayer}
                        pending={pendingAction !== null}
                        className="gap-3"
                    >
                        <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
                            <TextField
                                label={t('players.whitelist.addLabel')}
                                placeholder={t(
                                    'players.whitelist.addPlaceholder'
                                )}
                                required
                                value={newPlayerName}
                                list={suggestionsId}
                                autoComplete="off"
                                disabled={!canManage}
                                invalid={duplicate}
                                error={
                                    duplicate
                                        ? t('players.whitelist.alreadyListed')
                                        : undefined
                                }
                                onChange={(event) => {
                                    setNewPlayerName(event.currentTarget.value)
                                }}
                                className="w-full"
                                wrapperClassName="sm:grow"
                            />
                            <datalist id={suggestionsId}>
                                {suggestions.map((name) => (
                                    <option key={name} value={name} />
                                ))}
                            </datalist>
                            <Button
                                variant="primary"
                                type="submit"
                                aria-busy={pendingAction === 'add'}
                                disabled={
                                    !canManage ||
                                    pendingAction !== null ||
                                    !newPlayerName.trim() ||
                                    duplicate
                                }
                                className="shrink-0"
                            >
                                {pendingAction === 'add' ? (
                                    <FontAwesomeIcon
                                        icon={faSpinner}
                                        aria-hidden="true"
                                        className="animate-spin"
                                    />
                                ) : null}
                                {t('players.whitelist.add')}
                            </Button>
                        </div>
                    </Form>

                    {!serverAvailable && (
                        <p className="text-xs text-text-muted">
                            {t('players.whitelist.serverUnavailable')}
                        </p>
                    )}
                </div>
            </Panel>
        </section>
    )
}
