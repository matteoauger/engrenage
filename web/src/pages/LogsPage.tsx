import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery } from '@tanstack/react-query'

import { apiGet } from '../api/client'
import { endpoints } from '../api/endpoints'
import type {
    LogEntriesResponse,
    LogEntry,
    LogFilesResponse,
} from '../api/types'
import { LogEntriesTable } from '../components/logs/LogEntriesTable'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { Panel } from '../components/ui/Panel'
import { Page } from '../components/layout/Page'
import { PageStack } from '../components/layout/PageStack'
import { SelectField } from '../components/ui/form/SelectField'
import { TextField } from '../components/ui/form/TextField'

const EMPTY_ENTRIES: LogEntry[] = []

type Cursor = {
    timestamp: string
    id: number
}

type PaginationState = {
    filterKey: string
    pageIndex: number
    cursors: Array<Cursor | null>
    snapshotId: number | null
}

const EMPTY_PAGINATION: PaginationState = {
    filterKey: '',
    pageIndex: 0,
    cursors: [null],
    snapshotId: null,
}

const LEVELS = ['error', 'warning', 'info', 'debug'] as const

export function LogsPage() {
    const { t } = useTranslation()
    const scrollRef = useRef<HTMLDivElement>(null)
    const [searchText, setSearchText] = useState('')
    const [debouncedSearch, setDebouncedSearch] = useState('')
    const [selectedLevel, setSelectedLevel] = useState('')
    const [selectedSource, setSelectedSource] = useState('')
    const [pageSize, setPageSize] = useState(25)
    const [fromDraft, setFromDraft] = useState('')
    const [toDraft, setToDraft] = useState('')
    const [paginationState, setPaginationState] =
        useState<PaginationState>(EMPTY_PAGINATION)

    useEffect(() => {
        const timer = window.setTimeout(
            () => setDebouncedSearch(searchText.trim()),
            250
        )
        return () => window.clearTimeout(timer)
    }, [searchText])

    const from = fromDraft ? `${fromDraft}:00` : ''
    const to = toDraft ? `${toDraft}:59` : ''
    const filterKey = JSON.stringify([
        debouncedSearch,
        selectedLevel,
        selectedSource,
        from,
        to,
        pageSize,
    ])
    const pagination =
        paginationState.filterKey === filterKey
            ? paginationState
            : { ...EMPTY_PAGINATION, filterKey }
    const cursor = pagination.cursors[pagination.pageIndex] ?? null
    const latestPage =
        pagination.pageIndex === 0 && pagination.snapshotId === null

    const filesQuery = useQuery({
        queryKey: ['logs', 'files'],
        queryFn: () => apiGet<LogFilesResponse>(endpoints.logs.files),
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
        retry: false,
    })

    const queryParams = new URLSearchParams()
    if (debouncedSearch) queryParams.set('query', debouncedSearch)
    if (selectedLevel) queryParams.set('level', selectedLevel)
    if (selectedSource) queryParams.set('source', selectedSource)
    if (from) queryParams.set('from', from)
    if (to) queryParams.set('to', to)
    if (cursor) {
        queryParams.set('beforeTimestamp', cursor.timestamp)
        queryParams.set('beforeId', String(cursor.id))
    }
    if (pagination.snapshotId !== null) {
        queryParams.set('snapshotId', String(pagination.snapshotId))
    }
    queryParams.set('limit', String(pageSize))
    const entriesUrl = `${endpoints.logs.entries}?${queryParams.toString()}`
    const entriesQuery = useQuery({
        queryKey: [
            'logs',
            'entries',
            debouncedSearch,
            selectedLevel,
            selectedSource,
            from,
            to,
            pageSize,
            pagination.pageIndex,
            cursor?.timestamp,
            cursor?.id,
            pagination.snapshotId,
        ],
        queryFn: () => apiGet<LogEntriesResponse>(entriesUrl),
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
        retry: false,
    })

    const latestEntries = entriesQuery.data?.entries ?? EMPTY_ENTRIES

    function loadOlder() {
        const page = entriesQuery.data
        const nextTimestamp = page?.nextTimestamp
        const nextId = page?.nextId
        if (
            nextTimestamp === null ||
            nextTimestamp === undefined ||
            nextId === null ||
            nextId === undefined
        ) {
            return
        }
        setPaginationState({
            filterKey,
            pageIndex: pagination.pageIndex + 1,
            cursors: [
                ...pagination.cursors.slice(0, pagination.pageIndex + 1),
                { timestamp: nextTimestamp, id: nextId },
            ],
            snapshotId: pagination.snapshotId ?? page?.snapshotId ?? null,
        })
        if (scrollRef.current) scrollRef.current.scrollTop = 0
    }

    function loadNewer() {
        if (pagination.pageIndex === 0) return
        setPaginationState({
            ...pagination,
            pageIndex: pagination.pageIndex - 1,
        })
        if (scrollRef.current) scrollRef.current.scrollTop = 0
    }

    function jumpToLatest() {
        const alreadyLatest = latestPage
        setPaginationState({ ...EMPTY_PAGINATION, filterKey })
        if (scrollRef.current) scrollRef.current.scrollTop = 0
        if (alreadyLatest) void entriesQuery.refetch()
    }

    function refreshLogs() {
        void Promise.all([filesQuery.refetch(), entriesQuery.refetch()])
    }

    function clearFilters() {
        setSearchText('')
        setSelectedLevel('')
        setSelectedSource('')
        setFromDraft('')
        setToDraft('')
        setPaginationState(EMPTY_PAGINATION)
        if (scrollRef.current) scrollRef.current.scrollTop = 0
    }

    const hasActiveFilters = Boolean(
        searchText || selectedLevel || selectedSource || fromDraft || toDraft
    )
    const isInitialLoading = filesQuery.isPending || entriesQuery.isPending
    const hasError = filesQuery.isError || entriesQuery.isError
    return (
        <Page
            title={t('logs.title')}
            subtitle={t('logs.subtitle')}
            subtitleClassName="max-w-3xl"
            className="gap-5"
        >
            <PageStack className="min-h-0">
                {hasError && (
                    <Alert tone="warning">
                        {t('logs.loadError')}
                        <Button
                            variant="secondary"
                            size="sm"
                            className="ml-3"
                            onClick={() => {
                                void filesQuery.refetch()
                                void entriesQuery.refetch()
                            }}
                        >
                            {t('common.retry')}
                        </Button>
                    </Alert>
                )}

                <Panel title={t('logs.filtersHeading')}>
                    <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-[minmax(14rem,2fr)_minmax(12rem,1fr)_minmax(22rem,2fr)]">
                        <TextField
                            label={t('logs.searchLabel')}
                            type="search"
                            value={searchText}
                            maxLength={256}
                            onChange={(event) =>
                                setSearchText(event.target.value)
                            }
                            placeholder={t('logs.searchPlaceholder')}
                            className="h-10 min-w-0 bg-surface placeholder:text-text-muted/70"
                        />
                        <SelectField
                            label={t('logs.levelLabel')}
                            value={selectedLevel}
                            onChange={(event) =>
                                setSelectedLevel(event.target.value)
                            }
                            className="h-10 min-w-0 bg-surface capitalize"
                            options={[
                                { value: '', label: t('logs.allLevels') },
                                ...LEVELS.map((level) => ({
                                    value: level,
                                    label: t(`logs.levels.${level}`),
                                })),
                            ]}
                        />
                        <SelectField
                            label={t('logs.sourceLabel')}
                            value={selectedSource}
                            onChange={(event) =>
                                setSelectedSource(event.target.value)
                            }
                            className="h-10 min-w-0 bg-surface"
                            options={[
                                { value: '', label: t('logs.allSources') },
                                ...(filesQuery.data?.sources ?? []).map(
                                    (source) => ({
                                        value: source,
                                        label: source,
                                    })
                                ),
                            ]}
                        />
                        <div className="grid min-w-0 grid-cols-2 gap-3 md:col-span-2 xl:col-span-1">
                            <TextField
                                label={t('logs.fromLabel')}
                                type="datetime-local"
                                value={fromDraft}
                                onChange={(event) =>
                                    setFromDraft(event.target.value)
                                }
                                className="h-10 min-w-0 bg-surface px-2 sm:px-3"
                            />
                            <TextField
                                label={t('logs.toLabel')}
                                type="datetime-local"
                                value={toDraft}
                                onChange={(event) =>
                                    setToDraft(event.target.value)
                                }
                                className="h-10 min-w-0 bg-surface px-2 sm:px-3"
                            />
                        </div>
                    </div>

                    <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-border pt-3">
                        <SelectField
                            label={t('logs.pageSizeLabel')}
                            inline
                            inlineAlign="center"
                            value={pageSize}
                            onChange={(event) =>
                                setPageSize(Number(event.target.value))
                            }
                            className="h-9 w-20 bg-surface px-2 py-1"
                            options={[25, 50, 100].map((size) => ({
                                value: String(size),
                                label: String(size),
                            }))}
                        />
                        <div className="flex flex-wrap gap-2">
                            <Button
                                variant="secondary"
                                size="sm"
                                disabled={!hasActiveFilters}
                                onClick={clearFilters}
                            >
                                {t('logs.clearFilters')}
                            </Button>
                            <Button
                                variant="primary"
                                size="sm"
                                disabled={
                                    filesQuery.isFetching ||
                                    entriesQuery.isFetching
                                }
                                onClick={refreshLogs}
                            >
                                {filesQuery.isFetching ||
                                entriesQuery.isFetching
                                    ? t('common.loading')
                                    : t('logs.refreshButton')}
                            </Button>
                            <Button
                                variant="secondary"
                                size="sm"
                                onClick={jumpToLatest}
                            >
                                {t('logs.jumpLatest')}
                            </Button>
                        </div>
                    </div>
                </Panel>

                <LogEntriesTable
                    entries={latestEntries}
                    loading={isInitialLoading}
                    hasOlder={Boolean(
                        entriesQuery.data?.nextTimestamp &&
                        entriesQuery.data.nextId !== null
                    )}
                    hasNewer={pagination.pageIndex > 0}
                    pageNumber={pagination.pageIndex + 1}
                    onOlder={loadOlder}
                    onNewer={loadNewer}
                    scrollRef={scrollRef}
                />
            </PageStack>
        </Page>
    )
}
