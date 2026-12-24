import { useEffect, useMemo, useRef, useState } from 'react'
import {
    useInfiniteQuery,
    useQuery,
    useQueryClient,
} from '@tanstack/react-query'
import { useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faPuzzlePiece } from '@fortawesome/free-solid-svg-icons'

import { apiDelete, apiGet, apiPost } from '../api/client'
import { endpoints } from '../api/endpoints'
import type {
    AssignedVersionResponse,
    ModCatalogResponse,
    ModDetail,
    ModManifest,
    ModOperation,
    StagedMod,
    VersionsResponse,
} from '../api/types'
import { Page } from '../components/layout/Page'
import { PageStack } from '../components/layout/PageStack'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { ConfirmDialog } from '../components/ui/ConfirmDialog'
import { Panel } from '../components/ui/Panel'
import { SelectField } from '../components/ui/form/SelectField'
import { TextField } from '../components/ui/form/TextField'
import { cn } from '../lib/cn'
import { useToast } from '../components/toast'
import { MyModsPanel } from './mods/MyModsPanel'
import { ModDetailsDialog } from './mods/ModDetailsDialog'
import { ModsVersionSelect } from './mods/ModsVersionSelect'

const TABS = ['my-mods', 'explore'] as const
type Tab = (typeof TABS)[number]
type CatalogSort = 'recent' | 'downloads'
function uniqueCatalogItems(pages: ModCatalogResponse[] | undefined) {
    const seen = new Set<number>()
    return (
        pages?.flatMap((page) =>
            page.items.filter((item) => {
                if (seen.has(item.modDbId)) return false
                seen.add(item.modDbId)
                return true
            })
        ) ?? []
    )
}
type PendingConfirmation =
    | { kind: 'remove'; modId: string; dependents: string[] }
    | {
          kind: 'update-all'
          entries: { modId: string; releaseId: number }[]
      }

export function ModsPage() {
    const { t } = useTranslation()
    const [params, setParams] = useSearchParams()
    const queryClient = useQueryClient()
    const { push } = useToast()
    const notifiedJob = useRef<string | null>(null)
    const [search, setSearch] = useState('')
    const [submittedSearch, setSubmittedSearch] = useState('')
    const [searchSubmission, setSearchSubmission] = useState(0)
    const [compatibleOnly, setCompatibleOnly] = useState(true)
    const [catalogSort, setCatalogSort] = useState<CatalogSort>('recent')
    const [tab, setTab] = useState<Tab>(
        params.get('tab') === 'explore' ? 'explore' : 'my-mods'
    )
    const [selected, setSelected] = useState<number | null>(null)
    const [operation, setOperation] = useState<ModOperation | null>(null)
    const [operationKind, setOperationKind] = useState<'add' | 'update'>('add')
    const [requestError, setRequestError] = useState(false)
    const [checking, setChecking] = useState(false)
    const [confirmation, setConfirmation] =
        useState<PendingConfirmation | null>(null)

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
    const catalogQuery = useInfiniteQuery({
        queryKey: [
            'mods',
            'catalog',
            version,
            submittedSearch,
            compatibleOnly,
            submittedSearch ? 'relevance' : catalogSort,
            searchSubmission,
        ],
        initialPageParam: 0,
        queryFn: ({ pageParam }) =>
            apiGet<ModCatalogResponse>(
                endpoints.mods.catalog(
                    version,
                    submittedSearch,
                    compatibleOnly,
                    submittedSearch ? 'recent' : catalogSort,
                    pageParam
                )
            ),
        getNextPageParam: (lastPage) => lastPage.nextOffset ?? undefined,
        enabled: !!version && tab === 'explore',
        // Avoid replaying every loaded page on tab switches or window focus.
        // A new search submission, version, filter, or sort gets a fresh key.
        staleTime: Infinity,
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
        const finished = currentOperation
        if (finished?.state !== 'done' && finished?.state !== 'failed') return
        if (notifiedJob.current !== finished.id && operationKind === 'add') {
            notifiedJob.current = finished.id
            push({
                variant: finished.state === 'done' ? 'success' : 'error',
                title: t(
                    finished.state === 'done'
                        ? 'mods.added'
                        : 'mods.actionFailed'
                ),
                ...(finished.state === 'failed' && {
                    detail: t(
                        `mods.operationErrors.${finished.error ?? 'unknown'}`
                    ),
                }),
            })
        }
        if (finished.state === 'done') {
            void queryClient.invalidateQueries({
                queryKey: ['mods', 'manifest', finished.gameVersion],
            })
        }
    }, [currentOperation, operationKind, push, queryClient, t])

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
            setOperationKind('add')
            setOperation(result)
        } catch {
            setRequestError(true)
            push({ variant: 'error', title: t('mods.actionFailed') })
            await manifestQuery.refetch()
        }
    }

    async function checkCompatibility() {
        setChecking(true)
        setRequestError(false)
        try {
            const result = await apiPost<ModManifest>(
                endpoints.mods.check(version),
                undefined
            )
            queryClient.setQueryData(['mods', 'manifest', version], result)
        } catch {
            setRequestError(true)
        } finally {
            setChecking(false)
        }
    }

    async function removeMod(modId: string) {
        const current = manifestQuery.data
        if (!current) return
        const dependents = current.mods.filter((mod) =>
            Object.keys(mod.dependencies).some(
                (dependency) => dependency.toLowerCase() === modId.toLowerCase()
            )
        )
        if (dependents.length) {
            setConfirmation({
                kind: 'remove',
                modId,
                dependents: dependents.map((mod) => mod.name),
            })
            return
        }
        await performRemoval(modId)
    }

    async function performRemoval(modId: string) {
        const current = manifestQuery.data
        if (!current) return
        setRequestError(false)
        try {
            const result = await apiDelete<ModManifest>(
                endpoints.mods.entry(version, modId),
                { expectedRevision: current.revision }
            )
            queryClient.setQueryData(['mods', 'manifest', version], result)
        } catch {
            setRequestError(true)
            await manifestQuery.refetch()
        }
    }

    async function updateMods(
        entries: { modId: string; releaseId: number }[],
        confirmed = false
    ) {
        const current = manifestQuery.data
        if (!current || entries.length === 0) return
        if (entries.length > 1 && !confirmed) {
            setConfirmation({ kind: 'update-all', entries })
            return
        }
        setRequestError(false)
        try {
            const result =
                entries.length === 1
                    ? await apiPost<ModOperation>(
                          endpoints.mods.update(version, entries[0].modId),
                          {
                              releaseId: entries[0].releaseId,
                              expectedRevision: current.revision,
                          }
                      )
                    : await apiPost<ModOperation>(
                          endpoints.mods.updateAll(version),
                          {
                              entries,
                              expectedRevision: current.revision,
                          }
                      )
            setOperationKind('update')
            setOperation(result)
        } catch {
            setRequestError(true)
            await manifestQuery.refetch()
        }
    }

    function changeVersion(nextVersion: string) {
        setSelected(null)
        if (
            currentOperation?.state === 'done' ||
            currentOperation?.state === 'failed'
        ) {
            setOperation(null)
        }
        setParams((current) => {
            const next = new URLSearchParams(current)
            next.set('version', nextVersion)
            return next
        })
    }

    function changeTab(next: Tab) {
        setTab(next)
        setSelected(null)
        if (
            currentOperation?.state === 'done' ||
            currentOperation?.state === 'failed'
        ) {
            setOperation(null)
        }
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
    const confirmationTitle =
        confirmation?.kind === 'remove'
            ? t('mods.remove')
            : t('mods.updateAll', { count: confirmation?.entries.length ?? 0 })
    const confirmationBody =
        confirmation?.kind === 'remove'
            ? t('mods.confirmDependentRemoval', {
                  names: confirmation.dependents.join(', '),
              })
            : t('mods.confirmUpdateAll', {
                  count: confirmation?.entries.length ?? 0,
              })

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
                            <ModsVersionSelect
                                value={version}
                                versions={installedVersions}
                                assigned={assignedQuery.data?.version ?? null}
                                onChange={changeVersion}
                            />
                            <div
                                className="flex rounded-lg border bg-surface p-1"
                                role="tablist"
                                aria-label={t('mods.tabs')}
                            >
                                {TABS.map((item) => (
                                    <Button
                                        key={item}
                                        type="button"
                                        variant={
                                            tab === item
                                                ? 'primary'
                                                : 'secondary'
                                        }
                                        size="sm"
                                        role="tab"
                                        aria-selected={tab === item}
                                        onClick={() => changeTab(item)}
                                        className={cn(
                                            'rounded-md border-0 transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
                                            tab === item
                                                ? 'shadow-sm'
                                                : 'text-text-muted'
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
                                    </Button>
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
                                        {t(
                                            operationKind === 'add'
                                                ? 'mods.addingProgress'
                                                : 'mods.updatingProgress',
                                            {
                                                bytes: formatBytes(
                                                    operationQuery.data
                                                        ?.bytes ??
                                                        currentOperation.bytes
                                                ),
                                            }
                                        )}
                                    </span>
                                </div>
                            )}
                        {completed && (
                            <Alert tone="success">
                                <div className="flex items-center justify-between gap-3">
                                    <span>
                                        {t(
                                            operationKind === 'add'
                                                ? 'mods.added'
                                                : 'mods.updated'
                                        )}
                                    </span>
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
                            <MyModsPanel
                                manifest={manifestQuery.data}
                                loading={manifestQuery.isPending}
                                failed={manifestQuery.isError}
                                checking={checking}
                                busy={
                                    !!currentOperation &&
                                    (currentOperation.state === 'queued' ||
                                        currentOperation.state === 'running')
                                }
                                onRetry={() => void manifestQuery.refetch()}
                                onExplore={() => changeTab('explore')}
                                onCheck={() => void checkCompatibility()}
                                onReview={(id) => {
                                    changeTab('explore')
                                    setSelected(id)
                                }}
                                onUpdate={(modId, releaseId) =>
                                    void updateMods([{ modId, releaseId }])
                                }
                                onUpdateAll={(entries) =>
                                    void updateMods(entries)
                                }
                                onRemove={(id) => void removeMod(id)}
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
                                sort={catalogSort}
                                onSort={setCatalogSort}
                                searching={submittedSearch !== ''}
                                items={uniqueCatalogItems(
                                    catalogQuery.data?.pages
                                )}
                                supported={
                                    catalogQuery.data?.pages[0]
                                        ?.versionSupported ?? true
                                }
                                loading={catalogQuery.isPending}
                                failed={catalogQuery.isError}
                                hasMore={catalogQuery.hasNextPage}
                                loadingMore={catalogQuery.isFetchingNextPage}
                                onLoadMore={() =>
                                    void catalogQuery.fetchNextPage()
                                }
                                alreadyAdded={
                                    new Set(
                                        (manifestQuery.data?.mods ?? []).map(
                                            (mod) => mod.modDbId
                                        )
                                    )
                                }
                                detail={detailQuery.data}
                                selectedMod={manifestQuery.data?.mods.find(
                                    (mod) => mod.modDbId === selected
                                )}
                                detailSelected={selected !== null}
                                gameVersion={version}
                                detailLoading={detailQuery.isPending}
                                detailFailed={detailQuery.isError}
                                onRetryDetail={() => void detailQuery.refetch()}
                                onSelect={setSelected}
                                onClose={() => setSelected(null)}
                                onAdd={add}
                                onUpdate={(modId, releaseId) =>
                                    void updateMods([{ modId, releaseId }])
                                }
                                adding={
                                    !!currentOperation &&
                                    (currentOperation.state === 'queued' ||
                                        currentOperation.state === 'running')
                                }
                            />
                        )}
                    </>
                )}
            </PageStack>
            <ConfirmDialog
                open={confirmation !== null}
                title={confirmationTitle}
                body={confirmationBody}
                confirmLabel={
                    confirmation?.kind === 'remove'
                        ? t('mods.remove')
                        : t('mods.updateAll', {
                              count: confirmation?.entries.length ?? 0,
                          })
                }
                cancelLabel={t('common.cancel')}
                tone={confirmation?.kind === 'remove' ? 'danger' : 'default'}
                onCancel={() => setConfirmation(null)}
                onConfirm={() => {
                    const pending = confirmation
                    setConfirmation(null)
                    if (pending?.kind === 'remove') {
                        void performRemoval(pending.modId)
                    } else if (pending?.kind === 'update-all') {
                        void updateMods(pending.entries, true)
                    }
                }}
            />
        </Page>
    )
}

function Explore({
    query,
    onQuery,
    onSearch,
    compatibleOnly,
    onCompatibleOnly,
    sort,
    onSort,
    searching,
    items,
    supported,
    loading,
    failed,
    hasMore,
    loadingMore,
    onLoadMore,
    alreadyAdded,
    detail,
    selectedMod,
    detailSelected,
    gameVersion,
    detailLoading,
    detailFailed,
    onRetryDetail,
    onSelect,
    onClose,
    onAdd,
    onUpdate,
    adding,
}: {
    query: string
    onQuery: (value: string) => void
    onSearch: () => void
    compatibleOnly: boolean
    onCompatibleOnly: (value: boolean) => void
    sort: CatalogSort
    onSort: (value: CatalogSort) => void
    searching: boolean
    items: ModCatalogResponse['items']
    supported: boolean
    loading: boolean
    failed: boolean
    hasMore: boolean
    loadingMore: boolean
    onLoadMore: () => void
    alreadyAdded: Set<number>
    detail?: ModDetail
    selectedMod?: StagedMod
    detailSelected: boolean
    gameVersion: string
    detailLoading: boolean
    detailFailed: boolean
    onRetryDetail: () => void
    onSelect: (id: number) => void
    onClose: () => void
    onAdd: (modDbId: number, releaseId: number) => void
    onUpdate: (modId: string, releaseId: number) => void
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
            <div className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
                <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-text-muted">
                    <input
                        type="checkbox"
                        checked={compatibleOnly}
                        onChange={(event) =>
                            onCompatibleOnly(event.target.checked)
                        }
                        className="size-4 accent-accent"
                    />
                    {t('mods.compatibleOnly')}
                </label>
                {!searching && (
                    <SelectField
                        label={t('mods.sortBy')}
                        value={sort}
                        options={[
                            {
                                value: 'recent',
                                label: t('mods.sortRecent'),
                            },
                            {
                                value: 'downloads',
                                label: t('mods.sortDownloads'),
                            },
                        ]}
                        onChange={(event) =>
                            onSort(event.target.value as CatalogSort)
                        }
                        wrapperClassName="w-full sm:w-56"
                    />
                )}
            </div>
            {!supported && (
                <div className="rounded-lg border border-warning/40 bg-warning/5 px-4 py-5 text-sm text-warning">
                    {t('mods.noVersionTag')}
                </div>
            )}
            {!supported && compatibleOnly ? null : failed &&
              items.length === 0 ? (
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
            ) : items.length === 0 && !hasMore ? (
                <div className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.noResults')}
                </div>
            ) : items.length === 0 ? (
                <p className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.moreAvailable')}
                </p>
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
                                    <Button
                                        type="button"
                                        variant="link"
                                        size="sm"
                                        className="justify-start px-0 py-0 text-left text-sm font-semibold leading-snug"
                                        onClick={() => onSelect(mod.modDbId)}
                                    >
                                        {mod.name}
                                    </Button>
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
                                <Button
                                    type="button"
                                    variant="link"
                                    size="sm"
                                    className="justify-start px-0 py-0 text-xs"
                                    onClick={() => onSelect(mod.modDbId)}
                                >
                                    {t('mods.details')}
                                </Button>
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
            {failed && items.length > 0 && (
                <p role="alert" className="text-sm text-danger">
                    {t('mods.catalogFailed')}
                </p>
            )}
            {hasMore && !loading && (
                <div className="flex justify-center">
                    <Button
                        variant="secondary"
                        disabled={loadingMore}
                        onClick={onLoadMore}
                    >
                        {loadingMore ? t('mods.searching') : t('mods.loadMore')}
                    </Button>
                </div>
            )}
            <ModDetailsDialog
                detail={detail}
                selectedMod={selectedMod}
                selected={detailSelected}
                gameVersion={gameVersion}
                loading={detailLoading}
                failed={detailFailed}
                adding={adding}
                onRetry={onRetryDetail}
                onClose={onClose}
                onAdd={onAdd}
                onUpdate={onUpdate}
            />
        </div>
    )
}

function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
    return `${(bytes / 1048576).toFixed(1)} MB`
}
