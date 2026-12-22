import { useEffect, useMemo, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import {
    faArrowUpRightFromSquare,
    faBoxOpen,
    faPuzzlePiece,
} from '@fortawesome/free-solid-svg-icons'

import { apiGet, apiPost } from '../api/client'
import { endpoints } from '../api/endpoints'
import type {
    AssignedVersionResponse,
    ModCatalogResponse,
    ModDetail,
    ModManifest,
    ModOperation,
    VersionsResponse,
} from '../api/types'
import { Page } from '../components/layout/Page'
import { PageStack } from '../components/layout/PageStack'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { Panel } from '../components/ui/Panel'
import { SelectField } from '../components/ui/form/SelectField'
import { TextField } from '../components/ui/form/TextField'
import { Title } from '../components/ui/Title'
import { cn } from '../lib/cn'

const TABS = ['my-mods', 'explore'] as const
type Tab = (typeof TABS)[number]

export function ModsPage() {
    const { t } = useTranslation()
    const [params, setParams] = useSearchParams()
    const queryClient = useQueryClient()
    const [search, setSearch] = useState('')
    const [submittedSearch, setSubmittedSearch] = useState('')
    const [searchSubmission, setSearchSubmission] = useState(0)
    const [compatibleOnly, setCompatibleOnly] = useState(true)
    const [tab, setTab] = useState<Tab>(
        params.get('tab') === 'explore' ? 'explore' : 'my-mods'
    )
    const [selected, setSelected] = useState<number | null>(null)
    const [operation, setOperation] = useState<ModOperation | null>(null)
    const [requestError, setRequestError] = useState(false)

    const assignedQuery = useQuery({
        queryKey: ['mods-assigned-version'],
        queryFn: () =>
            apiGet<AssignedVersionResponse>(endpoints.server.assignedVersion),
    })
    const versionsQuery = useQuery({
        queryKey: ['versions'],
        queryFn: () => apiGet<VersionsResponse>(endpoints.versions.list),
    })
    const installedVersions = useMemo(
        () =>
            (versionsQuery.data?.versions ?? []).filter(
                (row) => row.install?.folderPresent
            ),
        [versionsQuery.data]
    )
    const requestedVersion = params.get('version')
    const version = installedVersions.some(
        (row) => row.name === requestedVersion
    )
        ? requestedVersion!
        : installedVersions.some(
                (row) => row.name === assignedQuery.data?.version
            )
          ? assignedQuery.data!.version!
          : (installedVersions[0]?.name ?? '')

    useEffect(() => {
        if (version && params.get('version') !== version) {
            setParams(
                (current) => {
                    const next = new URLSearchParams(current)
                    next.set('version', version)
                    return next
                },
                { replace: true }
            )
        }
    }, [version, params, setParams])

    const manifestQuery = useQuery({
        queryKey: ['mods', 'manifest', version],
        queryFn: () => apiGet<ModManifest>(endpoints.mods.version(version)),
        enabled: !!version,
    })
    const catalogQuery = useQuery({
        queryKey: [
            'mods',
            'catalog',
            version,
            submittedSearch,
            compatibleOnly,
            searchSubmission,
        ],
        queryFn: () =>
            apiGet<ModCatalogResponse>(
                endpoints.mods.catalog(version, submittedSearch, compatibleOnly)
            ),
        enabled: !!version && tab === 'explore',
    })
    const detailQuery = useQuery({
        queryKey: ['mods', 'detail', version, selected],
        queryFn: () =>
            apiGet<ModDetail>(endpoints.mods.detail(selected!, version)),
        enabled: !!version && selected !== null && tab === 'explore',
    })
    const operationQuery = useQuery({
        queryKey: ['mods', 'operation', operation?.id],
        queryFn: () =>
            apiGet<ModOperation>(endpoints.mods.operation(operation!.id)),
        enabled:
            !!operation &&
            (operation.state === 'queued' || operation.state === 'running'),
        refetchInterval: (query) => {
            const state = query.state.data?.state
            return state === 'queued' || state === 'running' ? 1000 : false
        },
    })
    const currentOperation = operationQuery.data ?? operation

    useEffect(() => {
        const finished = operationQuery.data
        if (finished?.state === 'done') {
            void queryClient.invalidateQueries({
                queryKey: ['mods', 'manifest', finished.gameVersion],
            })
        }
    }, [operationQuery.data, queryClient])

    async function add(modDbId: number, releaseId: number) {
        setRequestError(false)
        try {
            const result = await apiPost<ModOperation>(
                endpoints.mods.entries(version),
                {
                    modDbId,
                    releaseId,
                    expectedRevision: manifestQuery.data?.revision ?? 0,
                }
            )
            setOperation(result)
        } catch {
            setRequestError(true)
            await manifestQuery.refetch()
        }
    }

    function changeVersion(nextVersion: string) {
        setSelected(null)
        setOperation(null)
        setParams((current) => {
            const next = new URLSearchParams(current)
            next.set('version', nextVersion)
            return next
        })
    }

    function changeTab(next: Tab) {
        setTab(next)
        setSelected(null)
        setOperation(null)
        setRequestError(false)
        setParams(
            (current) => {
                const value = new URLSearchParams(current)
                value.set('tab', next === 'explore' ? 'explore' : 'my-mods')
                return value
            },
            { replace: true }
        )
    }

    const hasErrors = assignedQuery.isError || versionsQuery.isError
    const hasVersion = !!version
    const completed = currentOperation?.state === 'done'
    const failed = currentOperation?.state === 'failed'

    return (
        <Page title={t('mods.title')} subtitle={t('mods.subtitle')}>
            <PageStack>
                <Alert tone="info">
                    <span className="font-medium">
                        {t('mods.notAppliedTitle')}
                    </span>{' '}
                    {t('mods.notAppliedBody')}
                </Alert>

                {hasErrors && (
                    <Alert tone="danger">
                        <div className="flex items-center justify-between gap-3">
                            <span>{t('mods.loadFailed')}</span>
                            <Button
                                variant="secondary"
                                size="sm"
                                onClick={() =>
                                    void Promise.all([
                                        assignedQuery.refetch(),
                                        versionsQuery.refetch(),
                                    ])
                                }
                            >
                                {t('common.retry')}
                            </Button>
                        </div>
                    </Alert>
                )}

                {!hasErrors && installedVersions.length === 0 && (
                    <Panel
                        title={t('mods.noRunnerTitle')}
                        description={t('mods.noRunnerBody')}
                    >
                        <p className="text-sm text-text-muted">
                            {t('mods.installRunnerHint')}
                        </p>
                    </Panel>
                )}

                {hasVersion && (
                    <>
                        <div className="flex flex-col gap-3 border-b pb-3 sm:flex-row sm:items-end sm:justify-between">
                            <div className="w-full sm:max-w-xs">
                                <SelectField
                                    label={t('mods.gameVersion')}
                                    value={version}
                                    options={installedVersions.map((row) => ({
                                        value: row.name,
                                        label: row.name,
                                    }))}
                                    onChange={(event) =>
                                        changeVersion(event.target.value)
                                    }
                                />
                            </div>
                            <div
                                className="flex rounded-lg border bg-surface p-1"
                                role="tablist"
                                aria-label={t('mods.tabs')}
                            >
                                {TABS.map((item) => (
                                    <button
                                        key={item}
                                        type="button"
                                        role="tab"
                                        aria-selected={tab === item}
                                        onClick={() => changeTab(item)}
                                        className={cn(
                                            'rounded-md px-4 py-2 text-sm font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
                                            tab === item
                                                ? 'bg-accent text-white shadow-sm'
                                                : 'text-text-muted hover:text-text'
                                        )}
                                    >
                                        {t(
                                            `mods.${item === 'my-mods' ? 'myMods' : 'explore'}`
                                        )}
                                        {item === 'my-mods' &&
                                            manifestQuery.data && (
                                                <span
                                                    className={cn(
                                                        'ml-2 tabular-nums',
                                                        tab === item
                                                            ? 'text-white/75'
                                                            : 'text-text-muted/70'
                                                    )}
                                                >
                                                    {
                                                        manifestQuery.data.mods
                                                            .length
                                                    }
                                                </span>
                                            )}
                                    </button>
                                ))}
                            </div>
                        </div>

                        {(requestError || failed) && (
                            <Alert tone="danger">
                                <div className="flex items-center justify-between gap-3">
                                    <span>
                                        {failed
                                            ? t(
                                                  `mods.operationErrors.${currentOperation?.error ?? 'unknown'}`
                                              )
                                            : t('mods.actionFailed')}
                                    </span>
                                    <Button
                                        variant="secondary"
                                        size="sm"
                                        onClick={() => {
                                            setOperation(null)
                                            setRequestError(false)
                                            void manifestQuery.refetch()
                                        }}
                                    >
                                        {t('common.retry')}
                                    </Button>
                                </div>
                            </Alert>
                        )}
                        {currentOperation &&
                            (currentOperation.state === 'queued' ||
                                currentOperation.state === 'running') && (
                                <div
                                    role="status"
                                    className="flex items-center gap-3 rounded-lg border border-accent/30 bg-accent/5 px-4 py-3 text-sm"
                                >
                                    <span className="size-2 animate-pulse rounded-full bg-accent" />
                                    <span>
                                        {t('mods.addingProgress', {
                                            bytes: formatBytes(
                                                operationQuery.data?.bytes ??
                                                    currentOperation.bytes
                                            ),
                                        })}
                                    </span>
                                </div>
                            )}
                        {completed && (
                            <Alert tone="success">
                                <div className="flex items-center justify-between gap-3">
                                    <span>{t('mods.added')}</span>
                                    <Button
                                        variant="secondary"
                                        size="sm"
                                        onClick={() => changeTab('my-mods')}
                                    >
                                        {t('mods.viewMyMods')}
                                    </Button>
                                </div>
                            </Alert>
                        )}

                        {tab === 'my-mods' ? (
                            <MyMods
                                manifest={manifestQuery.data}
                                loading={manifestQuery.isPending}
                                failed={manifestQuery.isError}
                                onRetry={() => void manifestQuery.refetch()}
                                onExplore={() => changeTab('explore')}
                            />
                        ) : (
                            <Explore
                                query={search}
                                onQuery={setSearch}
                                onSearch={() => {
                                    setSubmittedSearch(search.trim())
                                    setSearchSubmission(
                                        (current) => current + 1
                                    )
                                }}
                                compatibleOnly={compatibleOnly}
                                onCompatibleOnly={setCompatibleOnly}
                                items={catalogQuery.data?.items ?? []}
                                supported={
                                    catalogQuery.data?.versionSupported ?? true
                                }
                                loading={catalogQuery.isPending}
                                failed={catalogQuery.isError}
                                alreadyAdded={
                                    new Set(
                                        (manifestQuery.data?.mods ?? []).map(
                                            (mod) => mod.modDbId
                                        )
                                    )
                                }
                                detail={detailQuery.data}
                                detailSelected={selected !== null}
                                gameVersion={version}
                                detailLoading={detailQuery.isPending}
                                detailFailed={detailQuery.isError}
                                onRetryDetail={() => void detailQuery.refetch()}
                                onSelect={setSelected}
                                onClose={() => setSelected(null)}
                                onAdd={add}
                                adding={
                                    !!currentOperation &&
                                    currentOperation.state !== 'failed'
                                }
                            />
                        )}
                    </>
                )}
            </PageStack>
        </Page>
    )
}

function MyMods({
    manifest,
    loading,
    failed,
    onRetry,
    onExplore,
}: {
    manifest?: ModManifest
    loading: boolean
    failed: boolean
    onRetry: () => void
    onExplore: () => void
}) {
    const { t } = useTranslation()
    return (
        <section aria-labelledby="my-mods-heading">
            <Title id="my-mods-heading" level="h2" className="sr-only">
                {t('mods.myMods')}
            </Title>
            {loading ? (
                <div
                    role="status"
                    className="rounded-lg border border-dashed p-10 text-center text-sm text-text-muted"
                >
                    {t('common.loading')}
                </div>
            ) : failed ? (
                <div className="rounded-lg border border-dashed p-10 text-center">
                    <p className="text-sm text-text-muted">
                        {t('mods.loadFailed')}
                    </p>
                    <Button
                        variant="secondary"
                        size="sm"
                        className="mt-3"
                        onClick={onRetry}
                    >
                        {t('common.retry')}
                    </Button>
                </div>
            ) : manifest?.mods.length ? (
                <ul className="divide-y rounded-lg border bg-surface">
                    {manifest.mods.map((mod) => (
                        <li
                            key={mod.modId}
                            className="flex flex-col gap-3 px-4 py-4 sm:flex-row sm:items-center sm:justify-between"
                        >
                            <div className="flex min-w-0 items-center gap-3">
                                <div className="grid size-10 shrink-0 place-items-center rounded-lg bg-accent/10 text-accent">
                                    <FontAwesomeIcon
                                        icon={faPuzzlePiece}
                                        aria-hidden="true"
                                    />
                                </div>
                                <div className="min-w-0">
                                    <p className="truncate font-medium">
                                        {mod.name}
                                    </p>
                                    <p className="mt-0.5 truncate font-mono text-xs text-text-muted">
                                        {mod.modId}
                                    </p>
                                </div>
                            </div>
                            <div className="flex items-center gap-3 pl-[52px] sm:pl-0">
                                <span className="rounded-md border bg-surface-raised px-2.5 py-1 font-mono text-xs">
                                    {mod.version}
                                </span>
                                <span className="text-xs text-text-muted">
                                    {formatBytes(mod.sizeBytes)}
                                </span>
                            </div>
                        </li>
                    ))}
                </ul>
            ) : (
                <div className="relative overflow-hidden rounded-xl border border-dashed bg-surface px-5 py-12 text-center sm:px-10">
                    <div className="pointer-events-none absolute inset-x-0 top-0 h-32 bg-gradient-to-b from-accent/5 to-transparent" />
                    <div className="relative mx-auto grid size-14 place-items-center rounded-2xl border bg-surface text-accent shadow-sm">
                        <FontAwesomeIcon
                            icon={faBoxOpen}
                            className="text-xl"
                            aria-hidden="true"
                        />
                    </div>
                    <Title level="h2" className="relative mt-5 text-lg">
                        {t('mods.emptyTitle')}
                    </Title>
                    <p className="relative mx-auto mt-2 max-w-md text-sm text-text-muted">
                        {t('mods.emptyBody')}
                    </p>
                    <Button
                        variant="primary"
                        className="relative mt-5"
                        onClick={onExplore}
                    >
                        {t('mods.browseCatalog')}
                    </Button>
                </div>
            )}
        </section>
    )
}

function Explore({
    query,
    onQuery,
    onSearch,
    compatibleOnly,
    onCompatibleOnly,
    items,
    supported,
    loading,
    failed,
    alreadyAdded,
    detail,
    detailSelected,
    gameVersion,
    detailLoading,
    detailFailed,
    onRetryDetail,
    onSelect,
    onClose,
    onAdd,
    adding,
}: {
    query: string
    onQuery: (value: string) => void
    onSearch: () => void
    compatibleOnly: boolean
    onCompatibleOnly: (value: boolean) => void
    items: ModCatalogResponse['items']
    supported: boolean
    loading: boolean
    failed: boolean
    alreadyAdded: Set<number>
    detail?: ModDetail
    detailSelected: boolean
    gameVersion: string
    detailLoading: boolean
    detailFailed: boolean
    onRetryDetail: () => void
    onSelect: (id: number) => void
    onClose: () => void
    onAdd: (modDbId: number, releaseId: number) => void
    adding: boolean
}) {
    const { t } = useTranslation()
    return (
        <div className="space-y-5">
            <form
                className="flex max-w-xl items-end gap-2"
                onSubmit={(event) => {
                    event.preventDefault()
                    onSearch()
                }}
            >
                <TextField
                    type="search"
                    label={t('mods.searchLabel')}
                    placeholder={t('mods.searchPlaceholder')}
                    wrapperClassName="min-w-0 flex-1"
                    value={query}
                    onChange={(event) => onQuery(event.target.value)}
                />
                <Button type="submit" variant="primary" className="shrink-0">
                    {t('mods.search')}
                </Button>
            </form>
            <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-text-muted">
                <input
                    type="checkbox"
                    checked={compatibleOnly}
                    onChange={(event) => onCompatibleOnly(event.target.checked)}
                    className="size-4 accent-accent"
                />
                {t('mods.compatibleOnly')}
            </label>
            {!supported ? (
                <div className="rounded-lg border border-warning/40 bg-warning/5 px-4 py-5 text-sm text-warning">
                    {t('mods.noVersionTag')}
                </div>
            ) : failed ? (
                <div className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.catalogFailed')}
                </div>
            ) : loading ? (
                <div
                    role="status"
                    className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted"
                >
                    {t('mods.searching')}
                </div>
            ) : items.length === 0 ? (
                <div className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.noResults')}
                </div>
            ) : (
                <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                    {items.map((mod) => (
                        <li
                            key={mod.modDbId}
                            className="group flex min-h-40 flex-col rounded-xl border bg-surface p-4 transition-[border-color,box-shadow,transform] hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-md"
                        >
                            <div className="flex items-start gap-3">
                                {mod.thumbnail ? (
                                    <img
                                        src={mod.thumbnail}
                                        alt=""
                                        className="size-11 shrink-0 rounded-lg border bg-surface-raised object-cover"
                                        loading="lazy"
                                    />
                                ) : (
                                    <div className="grid size-11 shrink-0 place-items-center rounded-lg border bg-surface-raised text-text-muted">
                                        <FontAwesomeIcon
                                            icon={faPuzzlePiece}
                                            aria-hidden="true"
                                        />
                                    </div>
                                )}
                                <div className="min-w-0">
                                    <button
                                        type="button"
                                        className="text-left font-semibold leading-snug hover:text-accent focus-visible:outline-2 focus-visible:outline-accent"
                                        onClick={() => onSelect(mod.modDbId)}
                                    >
                                        {mod.name}
                                    </button>
                                    <p className="mt-1 text-xs text-text-muted">
                                        {mod.selectedRelease
                                            ? t('mods.releaseVersion', {
                                                  version:
                                                      mod.selectedRelease
                                                          .version,
                                              })
                                            : t('mods.noCompatibleRelease')}
                                    </p>
                                </div>
                            </div>
                            <p className="mt-3 line-clamp-3 flex-1 text-sm leading-relaxed text-text-muted">
                                {mod.summary || t('mods.noSummary')}
                            </p>
                            <div className="mt-4 flex items-center justify-between gap-3 border-t pt-3">
                                <button
                                    type="button"
                                    className="text-xs font-medium text-accent hover:underline"
                                    onClick={() => onSelect(mod.modDbId)}
                                >
                                    {t('mods.details')}
                                </button>
                                {alreadyAdded.has(mod.modDbId) ? (
                                    <span className="rounded-full bg-success/10 px-2.5 py-1 text-xs font-medium text-success">
                                        {t('mods.added')}
                                    </span>
                                ) : (
                                    <Button
                                        size="sm"
                                        variant="primary"
                                        disabled={
                                            !mod.selectedRelease || adding
                                        }
                                        onClick={() =>
                                            mod.selectedRelease &&
                                            onAdd(
                                                mod.modDbId,
                                                mod.selectedRelease.releaseId
                                            )
                                        }
                                    >
                                        {t('mods.add')}
                                    </Button>
                                )}
                            </div>
                        </li>
                    ))}
                </ul>
            )}
            {detailSelected && (
                <div
                    className="fixed inset-0 z-[70] flex items-end justify-center bg-black/50 p-0 backdrop-blur-[2px] sm:items-center sm:p-5"
                    onClick={onClose}
                >
                    <section
                        role="dialog"
                        aria-modal="true"
                        aria-labelledby="mod-detail-title"
                        className="max-h-[90svh] w-full max-w-2xl overflow-y-auto rounded-t-2xl border bg-surface p-5 shadow-2xl sm:rounded-2xl sm:p-6"
                        onClick={(event) => event.stopPropagation()}
                    >
                        <div className="flex items-start justify-between gap-4">
                            <div className="flex min-w-0 items-center gap-3">
                                {detail?.thumbnail && (
                                    <img
                                        src={detail.thumbnail}
                                        alt=""
                                        className="size-12 rounded-lg border object-cover"
                                    />
                                )}
                                <div>
                                    <Title
                                        id="mod-detail-title"
                                        level="h2"
                                        className="text-xl"
                                    >
                                        {detail?.name ?? t('mods.details')}
                                    </Title>
                                    {detail && (
                                        <p className="mt-1 text-xs text-text-muted">
                                            {t('mods.modSide', {
                                                side: detail.side,
                                            })}
                                        </p>
                                    )}
                                </div>
                            </div>
                            <Button
                                variant="secondary"
                                size="sm"
                                onClick={onClose}
                            >
                                {t('common.close')}
                            </Button>
                        </div>
                        {detailLoading ? (
                            <p
                                role="status"
                                className="mt-6 text-sm text-text-muted"
                            >
                                {t('common.loading')}
                            </p>
                        ) : detailFailed || !detail ? (
                            <div className="mt-6 flex items-center justify-between gap-3 text-sm text-danger">
                                <span>{t('mods.detailFailed')}</span>
                                <Button
                                    variant="secondary"
                                    size="sm"
                                    onClick={onRetryDetail}
                                >
                                    {t('common.retry')}
                                </Button>
                            </div>
                        ) : (
                            <>
                                <p className="mt-5 max-h-40 overflow-y-auto whitespace-pre-wrap text-sm leading-relaxed text-text-muted">
                                    {detail.description ||
                                        t('mods.noDescription')}
                                </p>
                                <h3 className="mb-2 mt-6 text-sm font-semibold">
                                    {t('mods.releases')}
                                </h3>
                                <ul className="divide-y rounded-lg border">
                                    {detail.releases.map((release) => {
                                        const exactCompatible =
                                            release.compatibleGameVersions.includes(
                                                gameVersion
                                            )
                                        return (
                                            <li
                                                key={release.releaseId}
                                                className="flex items-center justify-between gap-3 px-3 py-3"
                                            >
                                                <div className="min-w-0">
                                                    <p className="font-mono text-sm">
                                                        {release.version}
                                                    </p>
                                                    <p className="mt-0.5 text-xs text-text-muted">
                                                        {exactCompatible
                                                            ? t(
                                                                  'mods.compatible'
                                                              )
                                                            : t(
                                                                  'mods.unavailable'
                                                              )}
                                                    </p>
                                                </div>
                                                <Button
                                                    size="sm"
                                                    variant="secondary"
                                                    disabled={
                                                        !exactCompatible ||
                                                        adding
                                                    }
                                                    onClick={() =>
                                                        onAdd(
                                                            detail.modDbId,
                                                            release.releaseId
                                                        )
                                                    }
                                                >
                                                    {t('mods.add')}
                                                </Button>
                                            </li>
                                        )
                                    })}
                                </ul>
                                <a
                                    className="mt-5 inline-flex items-center gap-2 text-sm font-medium text-accent hover:underline"
                                    href={`https://mods.vintagestory.at/show/mod/${detail.modDbId}`}
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    {t('mods.openModDb')}{' '}
                                    <FontAwesomeIcon
                                        icon={faArrowUpRightFromSquare}
                                        className="size-3"
                                        aria-hidden="true"
                                    />
                                </a>
                            </>
                        )}
                    </section>
                </div>
            )}
        </div>
    )
}

function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
    return `${(bytes / 1048576).toFixed(1)} MB`
}
