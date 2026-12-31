import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiGet, apiPost } from '../../api/client'
import { localizeApiError } from '../../api/errors'
import { endpoints } from '../../api/endpoints'
import type {
    AdoptionDecision,
    AdoptionPreview,
    AdoptionResult as AdoptionResponse,
    ModManifest,
} from '../../api/types'
import { Alert } from '../../components/ui/Alert'
import { Button } from '../../components/ui/Button'
import { Dialog } from '../../components/ui/Dialog'
import { SelectField } from '../../components/ui/form/SelectField'
import { ArchiveImportResult } from './ArchiveImportResult'

export function AdoptModsDialog({
    open,
    onClose,
}: {
    open: boolean
    onClose: (manifest?: ModManifest) => void
}) {
    const { t } = useTranslation()
    const client = useQueryClient()
    const [choices, setChoices] = useState<
        Record<string, AdoptionDecision['choice']>
    >({})
    const [pending, setPending] = useState(false)
    const [error, setError] = useState<string | null>(null)
    const [result, setResult] = useState<AdoptionResponse | null>(null)
    const previewQuery = useQuery({
        queryKey: ['mods', 'adoption-preview'],
        queryFn: () => apiGet<AdoptionPreview>(endpoints.mods.adoptionPreview),
        enabled: open,
        refetchOnMount: 'always',
    })
    const preview = previewQuery.data
    const choicesComplete =
        !!preview &&
        preview.conflicts.every((conflict) => choices[conflict.modId])
    const blocked =
        !preview ||
        preview.serverRunning ||
        !preview.activeVersion ||
        (preview.liveMods.length === 0 && preview.unsupported.length === 0)

    function close(manifest?: ModManifest) {
        setChoices({})
        setError(null)
        setResult(null)
        onClose(manifest)
    }

    async function adopt() {
        if (!preview || !choicesComplete || blocked || pending) return
        setPending(true)
        setError(null)
        try {
            const response = await apiPost<AdoptionResponse>(
                endpoints.mods.adopt,
                {
                    liveFingerprint: preview.liveFingerprint,
                    expectedTargetRevision: preview.expectedTargetRevision,
                    decisions: preview.conflicts.map((conflict) => ({
                        modId: conflict.modId,
                        choice: choices[conflict.modId],
                    })),
                }
            )
            setResult(response)
            await client.invalidateQueries({ queryKey: ['mods', 'deployment'] })
        } catch (reason) {
            setError(localizeApiError(t, reason))
            await previewQuery.refetch()
        } finally {
            setPending(false)
        }
    }

    return (
        <Dialog
            open={open}
            title={t('mods.adoption.title')}
            description={t('mods.adoption.description')}
            closeLabel={t('common.close')}
            onClose={() => {
                if (!pending) close()
            }}
            size="lg"
        >
            <div className="space-y-4 text-sm">
                {result ? (
                    <ArchiveImportResult result={result.archiveResult} />
                ) : pending ? (
                    <p role="status" className="flex items-center gap-3">
                        <span className="size-3 animate-pulse rounded-full bg-accent" />
                        {t('mods.adoption.adopting')}
                    </p>
                ) : previewQuery.isPending ? (
                    <p role="status">{t('common.loading')}</p>
                ) : previewQuery.isError ? (
                    <Alert tone="danger">{t('mods.adoption.loadFailed')}</Alert>
                ) : preview ? (
                    <>
                        <p>{t('mods.adoption.noLiveChanges')}</p>
                        {preview.serverRunning && (
                            <Alert tone="danger">
                                {t('mods.adoption.stopFirst')}
                            </Alert>
                        )}
                        {preview.unsupported.length > 0 && (
                            <Alert tone="warning">
                                <p>{t('mods.adoption.unsupported')}</p>
                                <ul className="mt-2 list-disc pl-5">
                                    {preview.unsupported.map((entry) => (
                                        <li key={entry}>{entry}</li>
                                    ))}
                                </ul>
                            </Alert>
                        )}
                        {preview.liveMods.length > 0 && (
                            <div>
                                <p className="font-medium">
                                    {t('mods.adoption.detected', {
                                        count: preview.liveMods.length,
                                    })}
                                </p>
                                <ul className="mt-1 list-disc pl-5 text-text-muted">
                                    {preview.liveMods.map((mod) => (
                                        <li key={mod.fileName}>
                                            {mod.modId} · {mod.version} ·{' '}
                                            {mod.fileName}
                                        </li>
                                    ))}
                                </ul>
                            </div>
                        )}
                        {preview.conflicts.map((conflict) => (
                            <SelectField
                                key={conflict.modId}
                                label={t('mods.adoption.conflict', {
                                    mod: conflict.modId,
                                })}
                                value={choices[conflict.modId] ?? ''}
                                options={[
                                    {
                                        value: '',
                                        label: t('mods.adoption.choose'),
                                    },
                                    {
                                        value: 'use_live',
                                        label: t('mods.adoption.useLive', {
                                            version: conflict.live.version,
                                        }),
                                    },
                                    {
                                        value: 'keep_staged',
                                        label: t('mods.adoption.keepStaged', {
                                            version: conflict.staged.version,
                                        }),
                                    },
                                ]}
                                disabled={pending}
                                onChange={(event) =>
                                    setChoices((current) => ({
                                        ...current,
                                        [conflict.modId]: event.target
                                            .value as AdoptionDecision['choice'],
                                    }))
                                }
                            />
                        ))}
                    </>
                ) : null}
                {error && <Alert tone="danger">{error}</Alert>}
                <div className="flex flex-wrap justify-end gap-2">
                    {result ? (
                        <Button
                            variant="primary"
                            onClick={() => close(result.manifest)}
                        >
                            {t('common.close')}
                        </Button>
                    ) : (
                        <>
                            <Button
                                variant="secondary"
                                disabled={pending}
                                onClick={() => close()}
                            >
                                {t('common.cancel')}
                            </Button>
                            <Button
                                variant="primary"
                                disabled={
                                    blocked || !choicesComplete || pending
                                }
                                aria-busy={pending}
                                onClick={() => void adopt()}
                            >
                                {pending
                                    ? t('mods.adoption.adopting')
                                    : t('mods.adoption.confirm')}
                            </Button>
                        </>
                    )}
                </div>
            </div>
        </Dialog>
    )
}
