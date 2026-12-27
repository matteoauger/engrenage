import { useEffect, useRef, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiGet, apiPost } from '../../api/client'
import { localizeApiError } from '../../api/errors'
import { endpoints } from '../../api/endpoints'
import type {
    DeploymentPreview,
    DeploymentStatus,
    ModManifest,
    ModOperation,
} from '../../api/types'
import { Alert } from '../../components/ui/Alert'
import { Button } from '../../components/ui/Button'
import { Dialog } from '../../components/ui/Dialog'

export function DeploymentPanel({
    version,
    manifest,
    status,
    busy,
}: {
    version: string
    manifest?: ModManifest
    status?: DeploymentStatus
    busy: boolean
}) {
    const { t } = useTranslation()
    const client = useQueryClient()
    const [preview, setPreview] = useState<DeploymentPreview | null>(null)
    const [pending, setPending] = useState(false)
    const [activeJob, setActiveJob] = useState<string | null>(null)
    const [error, setError] = useState<string | null>(null)
    const notifiedJob = useRef<string | null>(null)
    const jobQuery = useQuery({
        queryKey: ['mods', 'operation', activeJob],
        queryFn: () =>
            apiGet<ModOperation>(endpoints.mods.operation(activeJob!)),
        enabled: !!activeJob,
        refetchInterval: (query) =>
            query.state.data?.state === 'done' ||
            query.state.data?.state === 'failed'
                ? false
                : 1000,
    })
    useEffect(() => {
        const job = jobQuery.data
        if (
            !activeJob ||
            notifiedJob.current === activeJob ||
            (job?.state !== 'done' && job?.state !== 'failed')
        )
            return
        notifiedJob.current = activeJob
        void Promise.all([
            client.invalidateQueries({ queryKey: ['mods', 'deployment'] }),
            client.invalidateQueries({ queryKey: ['mods-assigned-version'] }),
        ])
    }, [activeJob, client, jobQuery.data])
    if (!manifest || !status) return null

    const active = version === status.activeVersion
    const applied = status.applied
    const differs = applied
        ? applied.gameVersion !== version ||
          applied.mods.length !== manifest.mods.length ||
          manifest.mods.some(
              (mod) =>
                  !applied.mods.some(
                      (item) =>
                          item.modId.toLowerCase() ===
                              mod.modId.toLowerCase() &&
                          item.sha256 === mod.sha256 &&
                          item.fileName === mod.fileName
                  )
          )
        : manifest.mods.length > 0
    const pendingChanges =
        active &&
        status.liveState !== 'unmanaged' &&
        status.liveState !== 'drift' &&
        differs
    const jobState = jobQuery.data?.state
    const isApplying =
        !!activeJob &&
        (jobState === undefined ||
            jobState === 'queued' ||
            jobState === 'running')
    const visiblePreview = jobState === 'done' ? null : preview
    const jobError =
        jobState === 'failed'
            ? t(`mods.operationErrors.${jobQuery.data?.error ?? 'unknown'}`)
            : null

    async function review() {
        if (pending) return
        setPending(true)
        setError(null)
        setActiveJob(null)
        try {
            const result = await apiPost<DeploymentPreview>(
                endpoints.mods.deploymentPreview,
                { targetVersion: version, expectedRevision: manifest?.revision }
            )
            setPreview(result)
        } catch (reason) {
            setError(localizeApiError(t, reason))
        } finally {
            setPending(false)
        }
    }

    async function apply() {
        if (!preview) return
        setPending(true)
        setError(null)
        try {
            const job = await apiPost<ModOperation>(
                endpoints.mods.deploymentApply,
                {
                    targetVersion: version,
                    expectedRevision: preview.expectedRevision,
                    previewToken: preview.token,
                }
            )
            setActiveJob(job.id)
            setPending(false)
        } catch (reason) {
            setError(localizeApiError(t, reason))
            await client.invalidateQueries({
                queryKey: ['mods', 'deployment'],
            })
            setPending(false)
        }
    }

    return (
        <section className="space-y-3">
            {status.liveState === 'unmanaged' ||
            status.liveState === 'drift' ? (
                <Alert tone="danger">
                    {t(`mods.deployment.${status.liveState}`)}
                </Alert>
            ) : null}
            {pendingChanges && (
                <Alert tone="info">{t('mods.deployment.pending')}</Alert>
            )}
            {jobState === 'done' && (
                <Alert tone="success">{t('mods.deployment.success')}</Alert>
            )}
            {error && <Alert tone="danger">{error}</Alert>}
            {(differs || !active) && (
                <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border bg-surface px-4 py-3">
                    <p className="text-sm text-text-muted">
                        {t(
                            active
                                ? 'mods.deployment.activeHint'
                                : 'mods.deployment.preparation'
                        )}
                    </p>
                    <Button
                        variant="primary"
                        disabled={busy || isApplying}
                        aria-busy={pending}
                        onClick={() => void review()}
                    >
                        {t(
                            active
                                ? 'mods.deployment.reviewApply'
                                : 'mods.deployment.reviewActivate'
                        )}
                    </Button>
                </div>
            )}
            <Dialog
                open={!!visiblePreview}
                title={t('mods.deployment.reviewTitle')}
                description={t('mods.deployment.reviewDescription')}
                closeLabel={t('common.close')}
                onClose={() => {
                    if (!pending && !isApplying) setPreview(null)
                }}
                size="lg"
            >
                {visiblePreview && (
                    <div className="space-y-4 text-sm">
                        <p className="font-medium">
                            {t('mods.deployment.target', {
                                version: visiblePreview.targetVersion,
                            })}
                        </p>
                        {(
                            [
                                ['added', visiblePreview.added],
                                ['updated', visiblePreview.updated],
                                ['removed', visiblePreview.removed],
                            ] as const
                        ).map(([kind, items]) =>
                            items.length ? (
                                <div key={kind}>
                                    <p className="font-medium">
                                        {t(`mods.deployment.${kind}`, {
                                            count: items.length,
                                        })}
                                    </p>
                                    <ul className="mt-1 list-disc pl-5 text-text-muted">
                                        {items.map((mod) => (
                                            <li key={`${kind}:${mod.modId}`}>
                                                {mod.modId} · {mod.version}
                                            </li>
                                        ))}
                                    </ul>
                                </div>
                            ) : null
                        )}
                        {visiblePreview.blockers.map((blocker) => (
                            <Alert key={blocker} tone="danger">
                                {t(
                                    `mods.deployment.blockers.${blocker.split(':')[0]}`,
                                    { mod: blocker.split(':')[1] }
                                )}
                            </Alert>
                        ))}
                        {visiblePreview.unknown.map((item) => (
                            <p key={item} className="text-text-muted">
                                {t('mods.deployment.unknown', {
                                    mod: item.split(':')[0],
                                })}
                            </p>
                        ))}
                        {visiblePreview.warnings.map((item) => (
                            <p key={item} className="text-text-muted">
                                {t(`mods.deployment.warnings.${item}`)}
                            </p>
                        ))}
                        {visiblePreview.added.length === 0 &&
                            visiblePreview.updated.length === 0 &&
                            visiblePreview.removed.length === 0 && (
                                <p>{t('mods.deployment.noChanges')}</p>
                            )}
                        {(error || jobError) && (
                            <Alert tone="danger">{error || jobError}</Alert>
                        )}
                        {isApplying && (
                            <p role="status">{t('mods.deployment.applying')}</p>
                        )}
                        <div className="flex flex-wrap justify-end gap-2">
                            <Button
                                variant="secondary"
                                disabled={pending || isApplying}
                                onClick={() => setPreview(null)}
                            >
                                {t('common.cancel')}
                            </Button>
                            <Button
                                variant="primary"
                                disabled={
                                    pending ||
                                    isApplying ||
                                    visiblePreview.blockers.length > 0
                                }
                                onClick={() => void apply()}
                            >
                                {pending
                                    ? t('mods.deployment.applying')
                                    : t('mods.deployment.confirm')}
                            </Button>
                        </div>
                    </div>
                )}
            </Dialog>
        </section>
    )
}
