import { useId, useMemo, useState, type FormEvent } from 'react'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faSpinner } from '@fortawesome/free-solid-svg-icons'
import { useTranslation } from 'react-i18next'

import type { PlayerInfo } from '../../api/types'
import { Button } from '../ui/Button'
import { TextField } from '../ui/form/TextField'
import { Title } from '../ui/Title'
import {
    getUnlistedPlayerSuggestions,
    isWhitelistNameDuplicate,
} from '../../lib/playerWhitelist'
import type { WhitelistActionKind } from '../../lib/playerWhitelist'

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
    pendingAction: WhitelistActionKind | null
    onAddPlayer: (name: string) => Promise<boolean>
    onSetWhitelistEnabled: (enabled: boolean) => void
}) {
    const { t } = useTranslation()
    const [newPlayerName, setNewPlayerName] = useState('')
    const inputId = useId()
    const suggestionsId = useId()
    const titleId = useId()
    const suggestions = useMemo(
        () => getUnlistedPlayerSuggestions(players),
        [players]
    )
    const duplicate = isWhitelistNameDuplicate(newPlayerName, players)

    async function handleAddPlayer(event: FormEvent<HTMLFormElement>) {
        event.preventDefault()
        if (!canManage || duplicate) return

        if (await onAddPlayer(newPlayerName)) setNewPlayerName('')
    }

    return (
        <section
            aria-labelledby={titleId}
            className="rounded-lg border bg-surface p-4"
        >
            <div className="grid gap-4 lg:grid-cols-[minmax(0,1.4fr)_minmax(16rem,0.6fr)] lg:items-end">
                <form
                    onSubmit={(event) => void handleAddPlayer(event)}
                    className="flex flex-col gap-3"
                >
                    <div>
                        <Title
                            level="h2"
                            id={titleId}
                            className="text-base font-semibold"
                        >
                            {t('players.whitelist.title')}
                        </Title>
                        <Title level="sub" className="mt-1">
                            {t('players.whitelist.description')}
                        </Title>
                    </div>
                    <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
                        <TextField
                            id={inputId}
                            label={t('players.whitelist.addLabel')}
                            placeholder={t('players.whitelist.addPlaceholder')}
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
                </form>

                <div className="flex items-center justify-between gap-4 rounded-md border bg-bg p-3">
                    <div className="min-w-0">
                        <Title level="h3" className="text-sm font-semibold">
                            {t('players.whitelist.enableLabel')}
                        </Title>
                        {whitelistEnabled === null && (
                            <p className="mt-1 text-xs text-text-muted">
                                {t('players.whitelist.modeUnknown')}
                            </p>
                        )}
                    </div>
                    <button
                        type="button"
                        role={whitelistEnabled === null ? undefined : 'switch'}
                        aria-label={t(
                            whitelistEnabled === null
                                ? 'players.whitelist.modeUnknown'
                                : 'players.whitelist.enableLabel'
                        )}
                        aria-checked={
                            whitelistEnabled === null
                                ? undefined
                                : whitelistEnabled
                        }
                        aria-busy={pendingAction === 'mode'}
                        disabled={
                            !canManage ||
                            pendingAction !== null ||
                            whitelistEnabled === null
                        }
                        onClick={() => onSetWhitelistEnabled(!whitelistEnabled)}
                        className={`relative inline-flex h-7 w-12 shrink-0 items-center rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent disabled:cursor-not-allowed disabled:opacity-50 ${
                            whitelistEnabled ? 'bg-accent' : 'bg-border'
                        }`}
                    >
                        <span
                            className={`inline-block size-5 rounded-full bg-surface shadow transition-transform ${
                                whitelistEnabled
                                    ? 'translate-x-6'
                                    : 'translate-x-1'
                            }`}
                        />
                    </button>
                </div>
            </div>

            {!serverAvailable && (
                <p className="mt-3 text-xs text-text-muted">
                    {t('players.whitelist.serverUnavailable')}
                </p>
            )}
        </section>
    )
}
