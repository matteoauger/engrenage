import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery, useQueryClient } from '@tanstack/react-query'

import { apiDelete, apiGet } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type {
    AssignedVersionResponse,
    VersionInfo,
    VersionsResponse,
} from '../../api/types'
import { localizeKnownApiError } from '../../api/errors'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { useToast } from '../toast'
import { Button } from '../ui/Button'
import { Chip } from '../ui/Chip'
import { DataTable, type Column } from '../ui/DataTable'
import { Panel } from '../ui/Panel'
import { ConfigQueryState } from './ConfigQueryState'

const MIB_IN_BYTES = 1048576

function isInFlight(state: string | undefined): boolean {
    return state === 'queued' || state === 'running'
}

const mib = (bytes: number | null | undefined): string =>
    ((bytes ?? 0) / MIB_IN_BYTES).toFixed(1)

/**
 * Bytes actually on disk: recorded sizes only count while their file or
 * folder is present. A completed download keeps its `download.bytes`
 * after the tarball is consumed by extraction, so guard each summand.
 */
const onDiskBytes = (version: VersionInfo): number =>
    (version.download?.filePresent ? (version.download?.bytes ?? 0) : 0) +
    (version.install?.folderPresent ? (version.install?.bytes ?? 0) : 0)

/**
 * Housekeeping: clean up versions kept on disk — the extracted runner
 * folders (and any tarball still around, e.g. mid-download). Sizes are
 * archive + folder bytes recorded at download/extraction time; the
 * assigned version is marked "in use" and cannot be removed. Deletions
 * go through `DELETE /api/versions/{version}/download`; the backend
 * cascades to the extracted runner folder, and the bulk action runs the
 * same call per version.
 */
export function HousekeepingPanel() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()

    const versionsQuery = useQuery({
        queryKey: ['versions'],
        queryFn: () => apiGet<VersionsResponse>(endpoints.versions.list),
    })
    const assignedQuery = useQuery({
        queryKey: ['server-version'],
        queryFn: () =>
            apiGet<AssignedVersionResponse>(endpoints.server.assignedVersion),
    })

    const assigned = assignedQuery.data?.version ?? null
    const versions = versionsQuery.data?.versions ?? []
    const onDisk = versions.filter(
        (version) =>
            version.download?.filePresent || version.install?.folderPresent
    )
    const unused = onDisk.filter((version) => version.name !== assigned)
    const totalBytes = onDisk.reduce(
        (sum, version) => sum + onDiskBytes(version),
        0
    )

    /** `string` = single version name, `'all'` = bulk action. */
    const [pendingDelete, setPendingDelete] = useState<string | 'all' | null>(
        null
    )
    const [busy, setBusy] = useState(false)

    async function invalidate() {
        await Promise.all([
            queryClient.invalidateQueries({ queryKey: ['versions'] }),
            queryClient.invalidateQueries({ queryKey: ['server-version'] }),
        ])
    }

    async function deleteOne(name: string) {
        setBusy(true)
        try {
            await apiDelete(endpoints.versions.download(name))
            push({
                variant: 'success',
                title: t('housekeeping.deleteSuccessToast', { version: name }),
            })
            await invalidate()
        } catch (err) {
            push({
                variant: 'error',
                title: t('housekeeping.deleteErrorToast', { version: name }),
                detail: localizeKnownApiError(t, err),
            })
        } finally {
            setBusy(false)
        }
    }

    async function deleteAllUnused() {
        setBusy(true)
        const targets = [...unused]
        try {
            let removed = 0
            let firstFailure: string | null = null
            // The backend coordinates version deletion, so submit a small
            // bounded batch to avoid serial network round trips without
            // flooding the server with every target at once.
            for (let index = 0; index < targets.length; index += 4) {
                const batch = targets.slice(index, index + 4)
                const results = await Promise.allSettled(
                    batch.map((version) =>
                        apiDelete(endpoints.versions.download(version.name))
                    )
                )
                results.forEach((result, resultIndex) => {
                    const version = batch[resultIndex]
                    if (!version) return
                    if (result.status === 'fulfilled') {
                        removed++
                    } else {
                        firstFailure ??= version.name
                    }
                })
            }

            if (removed > 0) {
                push({
                    variant: 'success',
                    title: t('housekeeping.deleteAllSuccessToast', {
                        total: removed,
                    }),
                })
                await invalidate()
            }
            if (firstFailure) {
                push({
                    variant: 'error',
                    title: t('housekeeping.deleteErrorToast', {
                        version: firstFailure,
                    }),
                })
            }
        } finally {
            setBusy(false)
        }
    }

    function onConfirm() {
        // Capture the target first: clearing closes the dialog for both
        // paths (the dialog must never linger behind the action).
        const target = pendingDelete
        setPendingDelete(null)
        if (target === 'all') {
            void deleteAllUnused()
        } else if (target) {
            void deleteOne(target)
        }
    }

    const hasData =
        versionsQuery.data !== undefined && assignedQuery.data !== undefined
    if (!hasData) {
        return (
            <Panel title={t('housekeeping.title')}>
                <ConfigQueryState
                    pending={versionsQuery.isPending || assignedQuery.isPending}
                    error={versionsQuery.isError || assignedQuery.isError}
                    onRetry={() => {
                        void Promise.all([
                            versionsQuery.refetch(),
                            assignedQuery.refetch(),
                        ])
                    }}
                />
            </Panel>
        )
    }

    const columns: Column<VersionInfo>[] = [
        {
            id: 'version',
            header: t('housekeeping.version'),
            cell: (version) => (
                <span className="flex min-w-0 items-center gap-2">
                    <span className="truncate">{version.name}</span>
                    {version.name === assigned && (
                        <Chip tone="success">{t('housekeeping.inUse')}</Chip>
                    )}
                </span>
            ),
        },
        {
            id: 'size',
            header: t('housekeeping.size'),
            className: 'text-right',
            cell: (version) => (
                <span className="text-xs text-text-muted">
                    {mib(onDiskBytes(version))} MiB
                </span>
            ),
        },
        {
            id: 'action',
            header: t('housekeeping.action'),
            className: 'text-right',
            cell: (version) =>
                version.name !== assigned ? (
                    <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => setPendingDelete(version.name)}
                        disabled={
                            busy ||
                            isInFlight(version.download?.state) ||
                            isInFlight(version.install?.state)
                        }
                        className="text-danger hover:underline px-0 hover:bg-transparent disabled:cursor-not-allowed disabled:opacity-50 disabled:no-underline"
                    >
                        {t('housekeeping.delete')}
                    </Button>
                ) : null,
        },
    ]

    return (
        <Panel
            title={t('housekeeping.title')}
            description={t('housekeeping.hint')}
            actions={
                unused.length > 0
                    ? [
                          {
                              label: t('housekeeping.deleteAll'),
                              onClick: () => setPendingDelete('all'),
                              variant: 'secondary',
                              disabled: busy,
                              className:
                                  'border-danger/40 text-danger hover:bg-danger/10',
                          },
                      ]
                    : []
            }
        >
            <DataTable
                columns={columns}
                rows={onDisk}
                getRowId={(version) => version.name}
                footerCells={[
                    t('housekeeping.total', { total: onDisk.length }),
                    `${mib(totalBytes)} MiB`,
                    '',
                ]}
                emptyState={
                    <p className="text-sm text-text-muted">
                        {t('housekeeping.empty')}
                    </p>
                }
            />

            <ConfirmDialog
                open={pendingDelete !== null}
                tone="danger"
                title={t('housekeeping.confirmTitle')}
                body={
                    pendingDelete === 'all'
                        ? t('housekeeping.confirmAllBody', {
                              total: unused.length,
                          })
                        : t('housekeeping.confirmBody', {
                              version: pendingDelete ?? '',
                          })
                }
                confirmLabel={t('housekeeping.delete')}
                cancelLabel={t('common.cancel')}
                onConfirm={onConfirm}
                onCancel={() => setPendingDelete(null)}
            />
        </Panel>
    )
}
