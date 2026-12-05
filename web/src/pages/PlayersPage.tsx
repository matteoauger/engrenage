import { useEffect, useMemo, useRef, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import {
    faArrowDownAZ,
    faArrowUpAZ,
    faCheck,
    faEllipsis,
    faMagnifyingGlass,
    faXmark,
} from '@fortawesome/free-solid-svg-icons'
import { useTranslation } from 'react-i18next'

import { apiGet } from '../api/client'
import { localizeKnownApiError } from '../api/errors'
import { endpoints } from '../api/endpoints'
import type { PlayerInfo, PlayersResponse } from '../api/types'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { DataTable, type Column } from '../components/ui/DataTable'
import { TextField } from '../components/ui/form/TextField'

type NameSort = 'ascending' | 'descending'

const EMPTY_PLAYERS: PlayerInfo[] = []

function playerName(player: PlayerInfo): string {
    return player.name?.trim() || player.playerId
}

function PlayerPresence({ status }: { status: PlayerInfo['onlineStatus'] }) {
    const { t } = useTranslation()
    const tone =
        status === 'online'
            ? 'bg-success'
            : status === 'unknown'
              ? 'bg-warning'
              : 'bg-text-muted/50'

    return (
        <span
            role="img"
            aria-label={t(`players.online.${status}`)}
            className={`inline-block size-3 rounded-full ring-2 ring-offset-2 ring-offset-surface ${tone} ${
                status === 'online'
                    ? 'ring-success/25'
                    : status === 'unknown'
                      ? 'ring-warning/25'
                      : 'ring-border'
            }`}
        >
            <span className="sr-only">{t(`players.online.${status}`)}</span>
        </span>
    )
}

function PlayerListCheck({
    listed,
    type,
}: {
    listed: boolean
    type: 'whitelist' | 'ban'
}) {
    const { t } = useTranslation()

    return (
        <span
            aria-label={t(
                listed ? `players.${type}.listed` : `players.${type}.notListed`
            )}
            className={
                listed
                    ? type === 'ban'
                        ? 'text-danger'
                        : 'text-success'
                    : undefined
            }
        >
            {listed ? (
                <FontAwesomeIcon icon={faCheck} aria-hidden="true" />
            ) : (
                <span className="sr-only">
                    {t(`players.${type}.notListed`)}
                </span>
            )}
        </span>
    )
}

function PlayerDetails({
    player,
    onOpen,
}: {
    player: PlayerInfo
    onOpen: (player: PlayerInfo) => void
}) {
    const { t } = useTranslation()
    const name = playerName(player)

    return (
        <Button
            variant="ghost"
            size="sm"
            onClick={() => onOpen(player)}
            aria-label={t('players.moreAbout', { name })}
            className="size-8 p-0"
        >
            <FontAwesomeIcon icon={faEllipsis} aria-hidden="true" />
        </Button>
    )
}

function PlayerDetailsDialog({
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
                    <p className="text-xs font-medium tracking-[0.12em] text-accent uppercase">
                        {t('players.detailsEyebrow')}
                    </p>
                    <h2
                        id="player-details-title"
                        className="mt-1 truncate text-lg font-semibold"
                    >
                        {playerName(player)}
                    </h2>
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
                <div>
                    <dt className="text-xs font-medium text-text-muted">
                        {t('players.lastJoined')}
                    </dt>
                    <dd className="mt-1 break-words">
                        {player.lastJoined ?? t('players.neverJoined')}
                    </dd>
                </div>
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

export function PlayersPage() {
    const { t, i18n } = useTranslation()
    const [search, setSearch] = useState('')
    const [nameSort, setNameSort] = useState<NameSort>('ascending')
    const [detailsPlayer, setDetailsPlayer] = useState<PlayerInfo | null>(null)

    const playersQuery = useQuery({
        queryKey: ['players'],
        queryFn: () => apiGet<PlayersResponse>(endpoints.players.list),
        refetchInterval: 3_000,
        refetchIntervalInBackground: false,
        retry: 1,
    })

    const players = playersQuery.data?.players ?? EMPTY_PLAYERS
    const visiblePlayers = useMemo(() => {
        const needle = search.trim().toLocaleLowerCase(i18n.language)
        const collator = new Intl.Collator(i18n.language, {
            sensitivity: 'base',
            numeric: true,
        })
        const filtered = needle
            ? players.filter((player) =>
                  [
                      playerName(player),
                      player.playerId,
                      player.roleCode ?? '',
                  ].some((value) =>
                      value.toLocaleLowerCase(i18n.language).includes(needle)
                  )
              )
            : players

        return [...filtered].sort((left, right) => {
            const comparison = collator.compare(
                playerName(left),
                playerName(right)
            )
            return nameSort === 'ascending' ? comparison : -comparison
        })
    }, [i18n.language, nameSort, players, search])

    const columns: Column<PlayerInfo>[] = [
        {
            id: 'status',
            header: t('players.status'),
            className: 'w-16 text-center',
            cell: (player) => <PlayerPresence status={player.onlineStatus} />,
        },
        {
            id: 'name',
            header: (
                <button
                    type="button"
                    aria-label={t('players.sortByName', {
                        direction: t(`players.sort.${nameSort}`),
                    })}
                    className="inline-flex items-center gap-2 rounded-sm text-left font-medium text-text hover:text-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
                    onClick={() =>
                        setNameSort((current) =>
                            current === 'ascending' ? 'descending' : 'ascending'
                        )
                    }
                >
                    {t('players.name')}
                    <FontAwesomeIcon
                        icon={
                            nameSort === 'ascending'
                                ? faArrowUpAZ
                                : faArrowDownAZ
                        }
                        aria-hidden="true"
                        className="text-accent"
                    />
                </button>
            ),
            ariaSort: nameSort,
            cell: (player) => (
                <span className="font-medium">{playerName(player)}</span>
            ),
        },
        {
            id: 'role',
            header: t('players.role'),
            cell: (player) => (
                <span className="font-mono text-xs">
                    {player.roleCode ?? t('players.unknownValue')}
                </span>
            ),
        },
        {
            id: 'whitelist',
            header: t('players.whitelist.question'),
            cell: (player) => (
                <PlayerListCheck
                    listed={player.whitelistStatus === 'listed'}
                    type="whitelist"
                />
            ),
        },
        {
            id: 'ban',
            header: t('players.ban.question'),
            cell: (player) => (
                <PlayerListCheck
                    listed={player.banStatus === 'listed'}
                    type="ban"
                />
            ),
        },
        {
            id: 'more',
            header: <span className="sr-only">{t('players.moreColumn')}</span>,
            className: 'w-12 text-right',
            cell: (player) => (
                <PlayerDetails player={player} onOpen={setDetailsPlayer} />
            ),
        },
    ]

    const queryError = playersQuery.isError
    const initialLoading = playersQuery.isPending && !playersQuery.data
    const initialError = queryError && !playersQuery.data

    return (
        <div className="flex flex-col gap-5">
            <div className="flex flex-col justify-between gap-3 sm:flex-row sm:items-end">
                <div>
                    <p className="text-xs font-medium tracking-[0.16em] text-accent uppercase">
                        {t('players.eyebrow')}
                    </p>
                    <h1 className="mt-1 text-2xl font-semibold tracking-tight">
                        {t('players.title')}
                    </h1>
                    <p className="mt-1 max-w-2xl text-sm text-text-muted">
                        {t('players.subtitle')}
                    </p>
                </div>
                <div
                    className="flex items-center gap-2 self-start rounded-md border bg-surface px-3 py-2 text-xs text-text-muted sm:self-auto"
                    aria-live="polite"
                >
                    <span
                        aria-hidden="true"
                        className={`size-2 rounded-full ${
                            playersQuery.isFetching
                                ? 'animate-pulse bg-accent'
                                : 'bg-success'
                        }`}
                    />
                    {playersQuery.isFetching
                        ? t('players.refreshing')
                        : t('players.refreshInterval')}
                </div>
            </div>

            {queryError && playersQuery.data && (
                <Alert tone="warning">{t('players.refreshFailed')}</Alert>
            )}

            <section
                aria-label={t('players.listLabel')}
                className="overflow-hidden rounded-lg border bg-surface"
            >
                <div className="flex flex-col gap-3 border-b p-3 sm:flex-row sm:items-center sm:justify-between sm:px-4">
                    <div className="flex items-baseline gap-2">
                        <h2 className="text-sm font-semibold">
                            {t('players.allPlayers')}
                        </h2>
                        {!initialLoading && !initialError && (
                            <span className="text-xs text-text-muted">
                                {t('players.playerCount', {
                                    count: visiblePlayers.length,
                                })}
                            </span>
                        )}
                    </div>
                    <div className="relative w-full sm:max-w-xs">
                        <FontAwesomeIcon
                            icon={faMagnifyingGlass}
                            aria-hidden="true"
                            className="pointer-events-none absolute top-1/2 left-3 size-3.5 -translate-y-1/2 text-text-muted"
                        />
                        <TextField
                            type="search"
                            aria-label={t('players.search')}
                            placeholder={t('players.searchPlaceholder')}
                            value={search}
                            onChange={(event) =>
                                setSearch(event.currentTarget.value)
                            }
                            className="w-full pl-9"
                        />
                    </div>
                </div>

                {initialLoading ? (
                    <div
                        role="status"
                        className="flex min-h-40 items-center justify-center px-4 text-sm text-text-muted"
                    >
                        {t('common.loading')}
                    </div>
                ) : initialError ? (
                    <div className="flex flex-col items-start gap-3 p-4">
                        <Alert tone="danger">
                            {localizeKnownApiError(t, playersQuery.error) ??
                                t('common.loadFailed')}
                        </Alert>
                        <Button
                            variant="secondary"
                            onClick={() => void playersQuery.refetch()}
                        >
                            {t('common.retry')}
                        </Button>
                    </div>
                ) : (
                    <DataTable
                        columns={columns}
                        rows={visiblePlayers}
                        getRowId={(player) => player.playerId}
                        pageSize={15}
                        emptyState={
                            <div className="flex min-h-40 flex-col items-center justify-center px-4 text-center">
                                <span className="mb-2 flex size-10 items-center justify-center rounded-full border bg-bg text-text-muted">
                                    <FontAwesomeIcon
                                        icon={faMagnifyingGlass}
                                        aria-hidden="true"
                                    />
                                </span>
                                <p className="text-sm font-medium">
                                    {search
                                        ? t('players.noSearchResults')
                                        : t('players.noPlayers')}
                                </p>
                                <p className="mt-1 max-w-sm text-xs text-text-muted">
                                    {search
                                        ? t('players.noSearchResultsHint')
                                        : t('players.noPlayersHint')}
                                </p>
                            </div>
                        }
                    />
                )}
            </section>
            <PlayerDetailsDialog
                player={detailsPlayer}
                onClose={() => setDetailsPlayer(null)}
            />
        </div>
    )
}
