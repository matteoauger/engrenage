import { useCallback, useEffect, useRef, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiDelete, apiGet, apiPost } from '../api/client'
import { endpoints } from '../api/endpoints'
import type { DeploymentStatus, ModManifest, ModOperation } from '../api/types'
import { Page } from '../components/layout/Page'
import { PageStack } from '../components/layout/PageStack'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { Panel } from '../components/ui/Panel'
import { cn } from '../lib/cn'
import { useToast } from '../components/toast'
import { MyModsPanel } from './mods/MyModsPanel'
import { ImportModsDialog } from './mods/ImportModsDialog'
import { ExplorePanel } from './mods/ExplorePanel'
import { ModDetailsDialog } from './mods/ModDetailsDialog'
import { ModsVersionSelect } from './mods/ModsVersionSelect'
import { DeploymentPanel } from './mods/DeploymentPanel'
import { AdoptModsDialog } from './mods/AdoptModsDialog'
import { UploadLocalModDialog } from './mods/UploadLocalModDialog'
import { ModsConfirmation } from './mods/ModsConfirmation'
import type { PendingConfirmation } from './mods/ModsConfirmation'
import { useModCatalog } from './mods/useModCatalog'
import { useModOperation } from './mods/useModOperation'
import { useModVersion } from './mods/useModVersion'
import {
    COMPATIBILITY_MAX_AGE_SECONDS,
    isCompatibilityStale,
} from './mods/compatibilityFreshness'

const TABS = ['my-mods', 'explore'] as const
type Tab = (typeof TABS)[number]
export function ModsPage() {
    const { t } = useTranslation()
    const {
        assignedQuery,
        versionsQuery,
        installedVersions,
        version,
        params,
        setParams,
        selectVersion,
    } = useModVersion()
    const queryClient = useQueryClient()
    const { push } = useToast()
    const tab: Tab = params.get('tab') === 'explore' ? 'explore' : 'my-mods'
    const catalog = useModCatalog(version, tab === 'explore')
    const { setSelected } = catalog
    const {
        currentOperation,
        operationKind,
        operationBytes,
        startOperation,
        clearOperation,
    } = useModOperation()
    const [requestError, setRequestError] = useState(false)
    const [checking, setChecking] = useState(false)
    const [showImport, setShowImport] = useState(false)
    const [showAdopt, setShowAdopt] = useState(false)
    const [showUpload, setShowUpload] = useState(false)
    const checkedOperation = useRef<string | null>(null)
    const autoCheckAttempts = useRef(new Map<string, number>())
    const checksInFlight = useRef(new Map<string, Promise<void>>())
    const submittingRef = useRef(false)
    const [submitting, setSubmitting] = useState(false)
    const [confirmation, setConfirmation] =
        useState<PendingConfirmation | null>(null)

    const manifestQuery = useQuery({
        queryKey: ['mods', 'manifest', version],
        queryFn: () => apiGet<ModManifest>(endpoints.mods.version(version)),
        enabled: !!version,
    })
    const deploymentQuery = useQuery({
        queryKey: ['mods', 'deployment'],
        queryFn: () => apiGet<DeploymentStatus>(endpoints.mods.deployment),
        refetchInterval: 10000,
    })
    const isJobRunning =
        currentOperation?.state === 'queued' ||
        currentOperation?.state === 'running'
    const busy = submitting || isJobRunning
    const operationDialogOpen =
        (operationKind === 'upload' && showUpload) ||
        (operationKind === 'import' && showImport)

    async function add(
        modDbId: number,
        releaseId: number,
        compatible = true,
        confirmed = false
    ) {
        if (!compatible && !confirmed) {
            setConfirmation({ kind: 'unconfirmed', modDbId, releaseId })
            return
        }
        if (submittingRef.current || isJobRunning) return
        submittingRef.current = true
        setSubmitting(true)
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
            startOperation(result, 'add')
        } catch {
            setRequestError(true)
            push({ variant: 'error', title: t('mods.actionFailed') })
            await manifestQuery.refetch()
        } finally {
            submittingRef.current = false
            setSubmitting(false)
        }
    }

    const checkCompatibility = useCallback(
        async (targetVersion = version, afterCurrent = false) => {
            let pending = checksInFlight.current.get(targetVersion)
            if (pending && !afterCurrent) return pending
            while (pending) {
                await pending
                pending = checksInFlight.current.get(targetVersion)
            }

            setRequestError(false)
            const request = apiPost<ModManifest>(
                endpoints.mods.check(targetVersion),
                undefined
            )
                .then((manifest) => {
                    queryClient.setQueryData(
                        ['mods', 'manifest', targetVersion],
                        manifest
                    )
                })
                .catch(() => {
                    setRequestError(true)
                })
            checksInFlight.current.set(targetVersion, request)
            setChecking(true)
            try {
                await request
            } finally {
                if (checksInFlight.current.get(targetVersion) === request)
                    checksInFlight.current.delete(targetVersion)
                setChecking(checksInFlight.current.size > 0)
            }
        },
        [queryClient, version]
    )

    useEffect(() => {
        if (
            currentOperation?.state !== 'done' ||
            checkedOperation.current === currentOperation.id
        )
            return
        checkedOperation.current = currentOperation.id
        void checkCompatibility(currentOperation.gameVersion, true)
    }, [checkCompatibility, currentOperation])

    useEffect(() => {
        const manifest = manifestQuery.data
        if (
            tab !== 'my-mods' ||
            manifestQuery.isPending ||
            manifestQuery.isError ||
            !manifest ||
            manifest.mods.length === 0 ||
            manifest.checkUnavailable ||
            !isCompatibilityStale(manifest)
        )
            return

        const lastAttempt = autoCheckAttempts.current.get(version)
        const now = Date.now() / 1000
        if (
            lastAttempt !== undefined &&
            now - lastAttempt < COMPATIBILITY_MAX_AGE_SECONDS
        )
            return

        autoCheckAttempts.current.set(version, now)
        void checkCompatibility(version)
    }, [
        checkCompatibility,
        manifestQuery.data,
        manifestQuery.isError,
        manifestQuery.isPending,
        tab,
        version,
    ])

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
        if (submittingRef.current || isJobRunning) return
        const current = manifestQuery.data
        if (!current) return
        submittingRef.current = true
        setSubmitting(true)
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
        } finally {
            submittingRef.current = false
            setSubmitting(false)
        }
    }

    async function updateMods(
        entries: { modId: string; releaseId: number }[],
        confirmed = false
    ) {
        const current = manifestQuery.data
        if (!current || entries.length === 0) return
        if (submittingRef.current || isJobRunning) return
        if (entries.length > 1 && !confirmed) {
            setConfirmation({ kind: 'update-all', entries })
            return
        }
        submittingRef.current = true
        setSubmitting(true)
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
            startOperation(result, 'update')
        } catch {
            setRequestError(true)
            await manifestQuery.refetch()
        } finally {
            submittingRef.current = false
            setSubmitting(false)
        }
    }

    function changeVersion(nextVersion: string) {
        setSelected(null)
        setRequestError(false)
        setShowImport(false)
        if (
            currentOperation?.state === 'done' ||
            currentOperation?.state === 'failed'
        ) {
            clearOperation()
        }
        selectVersion(nextVersion)
    }

    function changeTab(next: Tab) {
        setSelected(null)
        if (
            currentOperation?.state === 'done' ||
            currentOperation?.state === 'failed'
        ) {
            clearOperation()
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
    const completed =
        currentOperation?.state === 'done' &&
        currentOperation.gameVersion === version
    const failed =
        currentOperation?.state === 'failed' &&
        currentOperation.gameVersion === version

    return (
        <Page title={t('mods.title')} subtitle={t('mods.subtitle')}>
            <PageStack>
                {deploymentQuery.isError && (
                    <Alert tone="danger">
                        {t('mods.deployment.loadFailed')}
                    </Alert>
                )}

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
                        <DeploymentPanel
                            key={version}
                            version={version}
                            manifest={manifestQuery.data}
                            status={deploymentQuery.data}
                            busy={busy}
                        />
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

                        {(requestError || (failed && !operationDialogOpen)) && (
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
                                            clearOperation()
                                            setRequestError(false)
                                            void manifestQuery.refetch()
                                        }}
                                    >
                                        {t('common.retry')}
                                    </Button>
                                </div>
                            </Alert>
                        )}
                        {!operationDialogOpen &&
                            currentOperation?.gameVersion === version &&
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
                                                : operationKind === 'import'
                                                  ? 'mods.importingProgress'
                                                  : operationKind === 'upload'
                                                    ? 'mods.uploadingProgress'
                                                    : 'mods.updatingProgress',
                                            {
                                                bytes: formatBytes(
                                                    operationBytes
                                                ),
                                            }
                                        )}
                                    </span>
                                </div>
                            )}
                        {completed && !operationDialogOpen && (
                            <Alert tone="success">
                                <div className="flex items-center justify-between gap-3">
                                    <span>
                                        {t(
                                            operationKind === 'add'
                                                ? 'mods.added'
                                                : operationKind === 'import'
                                                  ? 'mods.imported'
                                                  : operationKind === 'upload'
                                                    ? 'mods.uploaded'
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
                                deployment={deploymentQuery.data}
                                loading={manifestQuery.isPending}
                                failed={manifestQuery.isError}
                                checking={checking}
                                busy={busy}
                                onRetry={() => void manifestQuery.refetch()}
                                onExplore={() => changeTab('explore')}
                                canImport={installedVersions.length > 1}
                                onImport={() => setShowImport(true)}
                                onAdopt={() => setShowAdopt(true)}
                                onUpload={() => setShowUpload(true)}
                                onCheck={() => void checkCompatibility()}
                                onReview={setSelected}
                                onUpdate={(modId, releaseId) =>
                                    void updateMods([{ modId, releaseId }])
                                }
                                onUpdateAll={(entries) =>
                                    void updateMods(entries)
                                }
                                onRemove={(id) => void removeMod(id)}
                            />
                        ) : (
                            <ExplorePanel
                                catalog={catalog}
                                staged={manifestQuery.data?.mods ?? []}
                                gameVersion={version}
                                onAdd={add}
                                adding={busy}
                            />
                        )}
                    </>
                )}
            </PageStack>
            <ModsConfirmation
                pending={confirmation}
                onCancel={() => setConfirmation(null)}
                onConfirm={(pending) => {
                    setConfirmation(null)
                    if (pending.kind === 'remove') {
                        void performRemoval(pending.modId)
                    } else if (pending.kind === 'update-all') {
                        void updateMods(pending.entries, true)
                    } else {
                        void add(
                            pending.modDbId,
                            pending.releaseId,
                            false,
                            true
                        )
                    }
                }}
            />
            <ModDetailsDialog
                detail={catalog.detailQuery.data}
                recommendedRelease={
                    catalog.items.find(
                        (mod) => mod.modDbId === catalog.selected
                    )?.selectedRelease ?? null
                }
                selectedMod={manifestQuery.data?.mods.find(
                    (mod) => mod.modDbId === catalog.selected
                )}
                selected={catalog.selected !== null}
                gameVersion={version}
                assignedVersion={assignedQuery.data?.version ?? null}
                loading={catalog.detailQuery.isPending}
                failed={catalog.detailQuery.isError}
                adding={busy}
                onRetry={() => void catalog.detailQuery.refetch()}
                onClose={() => setSelected(null)}
                onAdd={add}
                onUpdate={(modId, releaseId) =>
                    void updateMods([{ modId, releaseId }])
                }
            />
            {showImport && manifestQuery.data && (
                <ImportModsDialog
                    target={version}
                    targetRevision={manifestQuery.data.revision}
                    assigned={assignedQuery.data?.version ?? null}
                    operation={
                        operationKind === 'import' &&
                        currentOperation?.gameVersion === version
                            ? currentOperation
                            : undefined
                    }
                    onClose={() => {
                        setShowImport(false)
                        if (operationKind === 'import') clearOperation()
                    }}
                    onStarted={(job) => {
                        startOperation(job, 'import')
                    }}
                />
            )}
            <AdoptModsDialog
                open={showAdopt}
                onClose={(manifest) => {
                    setShowAdopt(false)
                    if (manifest) {
                        queryClient.setQueryData(
                            ['mods', 'manifest', manifest.gameVersion],
                            manifest
                        )
                    }
                    void queryClient.invalidateQueries({
                        queryKey: ['mods', 'deployment'],
                    })
                }}
            />
            {showUpload && manifestQuery.data && (
                <UploadLocalModDialog
                    open
                    version={version}
                    revision={manifestQuery.data.revision}
                    operation={
                        operationKind === 'upload' &&
                        currentOperation?.gameVersion === version
                            ? currentOperation
                            : undefined
                    }
                    onClose={() => {
                        setShowUpload(false)
                        if (operationKind === 'upload') clearOperation()
                    }}
                    onStarted={(job) => {
                        startOperation(job, 'upload')
                    }}
                />
            )}
        </Page>
    )
}

function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
    return `${(bytes / 1048576).toFixed(1)} MB`
}
