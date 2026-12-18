import { useCallback, useEffect, useMemo, useState } from 'react'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import {
    faArrowDownAZ,
    faArrowUpAZ,
    faBan,
    faFileCircleCheck,
    faMagnifyingGlass,
} from '@fortawesome/free-solid-svg-icons'
import { useTranslation } from 'react-i18next'

import { localizeKnownApiError } from '../../api/errors'
import type { PlayerInfo } from '../../api/types'
import { Alert } from '../ui/Alert'
import { Button } from '../ui/Button'
import { DataTable, type Column } from '../ui/DataTable'
import { TextField } from '../ui/form/TextField'
import { Title } from '../ui/Title'
import {
    compareLastJoined,
    compareNullableText,
    type SortDirection,
} from '../../lib/playerSort'
import { getBanRecordState } from '../../lib/playerBan'
import { isPlayerRoleCode } from '../../lib/playerRole'
import { PlayerActionMenu } from './PlayerActionMenu'
import { playerName } from './playerUtils'

type SortColumn = 'name' | 'lastJoined' | 'role'
type PlayerView = 'all' | 'banned' | 'whitelisted'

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
        />
    )
}

function PlayerAccess({ player, now }: { player: PlayerInfo; now: number }) {
    const { t } = useTranslation()
    const whitelisted = player.whitelistStatus === 'listed'
    const banState = getBanRecordState(player, now)
    const banned = banState !== 'not_banned'
    const activeBan = banState === 'active' || banState === 'permanent'
    const accessibleLabel =
        whitelisted && activeBan
            ? t('players.access.both')
            : whitelisted && banState === 'expired'
              ? t('players.access.whitelistedAndBanExpired')
              : whitelisted && banState === 'unknown'
                ? t('players.access.whitelistedAndBanUnknown')
                : whitelisted
                  ? t('players.whitelist.listed')
                  : activeBan
                    ? t('players.ban.listed')
                    : banState === 'expired'
                      ? t('players.access.expiredBan')
                      : banState === 'unknown'
                        ? t('players.access.unknownBan')
                        : t('players.access.none')
    const banIconTone =
        banState === 'expired'
            ? 'text-text-muted'
            : banState === 'unknown'
              ? 'text-warning'
              : 'text-danger'
    const banTooltip =
        banState === 'expired'
            ? t('players.access.expiredBan')
            : banState === 'unknown'
              ? t('players.access.unknownBan')
              : t('players.ban.listed')

    return (
        <span
            role="img"
            aria-label={accessibleLabel}
            className="inline-flex min-h-4 min-w-4 items-center justify-center gap-1"
        >
            {whitelisted && (
                <span title={t('players.whitelist.listed')}>
                    <FontAwesomeIcon
                        icon={faFileCircleCheck}
                        aria-hidden="true"
                        className="text-success"
                    />
                </span>
            )}
            {banned && (
                <span title={banTooltip}>
                    <FontAwesomeIcon
                        icon={faBan}
                        aria-hidden="true"
                        className={banIconTone}
                    />
                </span>
            )}
        </span>
    )
}

export function PlayersTable({
    players,
    serverAvailable,
    actionPending,
    initialLoading,
    initialError,
    error,
    onRetry,
    onOpenDetails,
    onWhitelistChange,
    onKick,
    onBan,
    onUnban,
    onChangeRole,
}: {
    players: PlayerInfo[]
    serverAvailable: boolean
    actionPending: boolean
    initialLoading: boolean
    initialError: boolean
    error: unknown
    onRetry: () => void
    onOpenDetails: (player: PlayerInfo) => void
    onWhitelistChange: (player: PlayerInfo) => void
    onKick: (player: PlayerInfo) => void
    onBan: (player: PlayerInfo) => void
    onUnban: (player: PlayerInfo) => void
    onChangeRole: (player: PlayerInfo) => void
}) {
    const { t, i18n } = useTranslation()
    const [search, setSearch] = useState('')
    const [view, setView] = useState<PlayerView>('all')
    const [sort, setSort] = useState<{
        column: SortColumn
        direction: SortDirection
    }>({ column: 'name', direction: 'ascending' })
    const [now, setNow] = useState(() => Date.now())

    useEffect(() => {
        const timer = window.setInterval(() => setNow(Date.now()), 60_000)
        return () => window.clearInterval(timer)
    }, [])

    const dateFormatter = useMemo(
        () =>
            new Intl.DateTimeFormat(i18n.language, {
                dateStyle: 'medium',
                timeStyle: 'short',
            }),
        [i18n.language]
    )

    const localizedRoleName = useCallback(
        (roleCode: string | null) => {
            const trimmedRoleCode = roleCode?.trim()
            if (!trimmedRoleCode) return null
            const normalized = trimmedRoleCode.toLowerCase()
            return isPlayerRoleCode(normalized)
                ? t(`players.roleNames.${normalized}`)
                : trimmedRoleCode
        },
        [t]
    )

    const visiblePlayers = useMemo(() => {
        const scopedPlayers =
            view === 'banned'
                ? players.filter((player) => player.banStatus === 'listed')
                : view === 'whitelisted'
                  ? players.filter(
                        (player) => player.whitelistStatus === 'listed'
                    )
                  : players
        const needle = search.trim().toLocaleLowerCase(i18n.language)
        const collator = new Intl.Collator(i18n.language, {
            sensitivity: 'base',
            numeric: true,
        })
        const filtered = needle
            ? scopedPlayers.filter((player) =>
                  [
                      playerName(player),
                      player.playerId,
                      player.roleCode ?? '',
                  ].some((value) =>
                      value.toLocaleLowerCase(i18n.language).includes(needle)
                  )
              )
            : scopedPlayers

        return [...filtered].sort((left, right) => {
            if (sort.column === 'lastJoined') {
                return compareLastJoined(
                    left.lastJoined,
                    right.lastJoined,
                    collator,
                    sort.direction
                )
            }
            if (sort.column === 'role') {
                return compareNullableText(
                    localizedRoleName(left.roleCode),
                    localizedRoleName(right.roleCode),
                    collator,
                    sort.direction
                )
            }
            const comparison = collator.compare(
                playerName(left),
                playerName(right)
            )
            return sort.direction === 'ascending' ? comparison : -comparison
        })
    }, [i18n.language, localizedRoleName, players, search, sort, view])

    function sortHeader(column: SortColumn, label: string) {
        const direction = sort.column === column ? sort.direction : 'ascending'
        const directionLabel = t(`players.sort.${direction}`)
        const ariaLabel =
            column === 'name'
                ? t('players.sortByName', { direction: directionLabel })
                : t('players.sortByColumn', {
                      column: label,
                      direction: directionLabel,
                  })

        return (
            <button
                type="button"
                aria-label={ariaLabel}
                className="inline-flex items-center gap-2 rounded-sm text-left font-medium text-text hover:text-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
                onClick={() =>
                    setSort((current) =>
                        current.column === column
                            ? {
                                  column,
                                  direction:
                                      current.direction === 'ascending'
                                          ? 'descending'
                                          : 'ascending',
                              }
                            : { column, direction: 'ascending' }
                    )
                }
            >
                {label}
                <FontAwesomeIcon
                    icon={
                        direction === 'ascending' ? faArrowUpAZ : faArrowDownAZ
                    }
                    aria-hidden="true"
                    className="text-accent"
                />
            </button>
        )
    }

    const columns: Column<PlayerInfo>[] = [
        {
            id: 'status',
            header: t('players.status'),
            className: 'w-16 text-center',
            cell: (player) => <PlayerPresence status={player.onlineStatus} />,
        },
        {
            id: 'name',
            header: sortHeader('name', t('players.name')),
            ariaSort: sort.column === 'name' ? sort.direction : 'none',
            cell: (player) => (
                <span className="font-medium">{playerName(player)}</span>
            ),
        },
        {
            id: 'lastJoined',
            header: sortHeader('lastJoined', t('players.lastJoined')),
            className: 'min-w-36',
            ariaSort: sort.column === 'lastJoined' ? sort.direction : 'none',
            cell: (player) => (
                <span className="text-xs text-text-muted">
                    {player.lastJoined?.trim() || t('players.neverJoined')}
                </span>
            ),
        },
        {
            id: 'role',
            header: sortHeader('role', t('players.role')),
            ariaSort: sort.column === 'role' ? sort.direction : 'none',
            cell: (player) => (
                <span>
                    {localizedRoleName(player.roleCode) ??
                        t('players.unknownValue')}
                </span>
            ),
        },
        ...(view === 'banned'
            ? [
                  {
                      id: 'banExpires',
                      header: t('players.moderation.expiresHeader'),
                      className: 'min-w-40',
                      cell: (player: PlayerInfo) => {
                          const banState = getBanRecordState(player, now)
                          const untilDate = player.banEntry?.untilDate?.trim()

                          if (banState === 'permanent') {
                              return (
                                  <span className="text-xs text-text-muted">
                                      {t('players.moderation.permanent')}
                                  </span>
                              )
                          }
                          if (banState === 'unknown') {
                              return (
                                  <span className="text-xs text-warning">
                                      {t('players.moderation.expiryUnknown')}
                                  </span>
                              )
                          }
                          if (banState === 'active' || banState === 'expired') {
                              const expiry = Date.parse(untilDate ?? '')
                              const date = dateFormatter.format(
                                  new Date(expiry)
                              )
                              return (
                                  <span
                                      className={`text-xs ${
                                          banState === 'expired'
                                              ? 'text-text-muted'
                                              : 'text-text'
                                      }`}
                                  >
                                      {banState === 'expired'
                                          ? t('players.moderation.expiredAt', {
                                                date,
                                            })
                                          : date}
                                  </span>
                              )
                          }

                          return (
                              <span className="text-xs text-text-muted">—</span>
                          )
                      },
                  },
              ]
            : []),
        {
            id: 'access',
            header: t('players.access.header'),
            className: 'w-20 text-center',
            cell: (player) => <PlayerAccess player={player} now={now} />,
        },
        {
            id: 'more',
            header: t('players.actions'),
            className: 'w-12 text-right',
            cell: (player) => (
                <PlayerActionMenu
                    player={player}
                    onOpenDetails={onOpenDetails}
                    onWhitelistChange={onWhitelistChange}
                    onKick={onKick}
                    onBan={onBan}
                    onUnban={onUnban}
                    onChangeRole={onChangeRole}
                    serverAvailable={serverAvailable}
                    actionPending={actionPending}
                />
            ),
        },
    ]

    return (
        <section
            aria-label={t('players.listLabel')}
            className="overflow-hidden rounded-lg border bg-surface"
        >
            <div className="flex flex-col gap-3 border-b p-3 sm:flex-row sm:items-center sm:justify-between sm:px-4">
                <div className="flex flex-wrap items-center gap-3">
                    <div className="flex items-baseline gap-2 w-48">
                        <Title level="h2" className="text-sm font-semibold">
                            {t(
                                view === 'banned'
                                    ? 'players.bannedPlayers'
                                    : view === 'whitelisted'
                                      ? 'players.whitelistedPlayers'
                                      : 'players.allPlayers'
                            )}
                        </Title>
                        {!initialLoading && !initialError && (
                            <span className="text-xs text-text-muted">
                                {t('players.playerCount', {
                                    count: visiblePlayers.length,
                                })}
                            </span>
                        )}
                    </div>
                    <div
                        role="group"
                        aria-label={t('players.viewFilterLabel')}
                        className="flex items-center gap-1"
                    >
                        <Button
                            variant={view === 'all' ? 'secondary' : 'ghost'}
                            size="sm"
                            aria-pressed={view === 'all'}
                            onClick={() => setView('all')}
                        >
                            {t('players.viewAll')}
                        </Button>
                        <Button
                            variant={view === 'banned' ? 'secondary' : 'ghost'}
                            size="sm"
                            aria-pressed={view === 'banned'}
                            onClick={() => setView('banned')}
                        >
                            {t('players.viewBanned')}
                        </Button>
                        <Button
                            variant={
                                view === 'whitelisted' ? 'secondary' : 'ghost'
                            }
                            size="sm"
                            aria-pressed={view === 'whitelisted'}
                            onClick={() => setView('whitelisted')}
                        >
                            {t('players.viewWhitelisted')}
                        </Button>
                    </div>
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
                        {localizeKnownApiError(t, error) ??
                            t('common.loadFailed')}
                    </Alert>
                    <Button variant="secondary" onClick={onRetry}>
                        {t('common.retry')}
                    </Button>
                </div>
            ) : (
                <DataTable
                    key={`${view}:${search}`}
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
                                    : t(
                                          view === 'banned'
                                              ? 'players.noBannedPlayers'
                                              : view === 'whitelisted'
                                                ? 'players.noWhitelistedPlayers'
                                                : 'players.noPlayers'
                                      )}
                            </p>
                            <p className="mt-1 max-w-sm text-xs text-text-muted">
                                {search
                                    ? t('players.noSearchResultsHint')
                                    : t(
                                          view === 'banned'
                                              ? 'players.noBannedPlayersHint'
                                              : view === 'whitelisted'
                                                ? 'players.noWhitelistedPlayersHint'
                                                : 'players.noPlayersHint'
                                      )}
                            </p>
                        </div>
                    }
                />
            )}
        </section>
    )
}
