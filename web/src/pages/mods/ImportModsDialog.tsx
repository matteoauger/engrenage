import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiGet, apiPost } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { ModImportSources, ModOperation } from '../../api/types'
import { Button } from '../../components/ui/Button'
import { Dialog } from '../../components/ui/Dialog'
import { SelectField } from '../../components/ui/form/SelectField'

export function ImportModsDialog({
    target,
    targetRevision,
    assigned,
    onClose,
    onStarted,
}: {
    target: string
    targetRevision: number
    assigned: string | null
    onClose: () => void
    onStarted: (job: ModOperation) => void
}) {
    const { t } = useTranslation()
    const [choice, setChoice] = useState<string | null>(null)
    const [pending, setPending] = useState(false)
    const [failed, setFailed] = useState(false)
    const sources = useQuery({
        queryKey: ['mods', 'import-sources', target],
        queryFn: () =>
            apiGet<ModImportSources>(endpoints.mods.importSources(target)),
    })
    const options = sources.data?.sources ?? []
    const selected =
        options.find((source) => source.version === choice) ??
        options.find((source) => source.version === assigned) ??
        options[0]

    async function submit() {
        if (!selected || pending) return
        setPending(true)
        setFailed(false)
        try {
            const job = await apiPost<ModOperation>(
                endpoints.mods.import(target),
                {
                    sourceVersion: selected.version,
                    expectedSourceRevision: selected.revision,
                    expectedTargetRevision: targetRevision,
                }
            )
            onStarted(job)
        } catch {
            setFailed(true)
            void sources.refetch()
        } finally {
            setPending(false)
        }
    }

    return (
        <Dialog
            open
            title={t('mods.importTitle')}
            description={t('mods.importDescription')}
            closeLabel={t('common.close')}
            onClose={onClose}
        >
            {sources.isPending ? (
                <p role="status">{t('common.loading')}</p>
            ) : sources.isError ? (
                <div role="alert" className="space-y-3">
                    <p>{t('mods.importSourcesFailed')}</p>
                    <Button
                        variant="secondary"
                        onClick={() => void sources.refetch()}
                    >
                        {t('common.retry')}
                    </Button>
                </div>
            ) : options.length === 0 ? (
                <p className="text-sm text-text-muted">
                    {t('mods.importNoSources')}
                </p>
            ) : (
                <SelectField
                    label={t('mods.importSource')}
                    value={selected?.version ?? ''}
                    options={options.map((source) => ({
                        value: source.version,
                        label: t('mods.importSourceOption', {
                            version: source.version,
                            count: source.modCount,
                        }),
                    }))}
                    onChange={(event) => setChoice(event.target.value)}
                    className="w-full"
                />
            )}
            {failed && (
                <p role="alert" className="mt-3 text-sm text-danger">
                    {t('mods.importFailed')}
                </p>
            )}
            <div className="mt-5 flex flex-wrap justify-end gap-2">
                <Button
                    variant="secondary"
                    onClick={onClose}
                    disabled={pending}
                >
                    {t('common.cancel')}
                </Button>
                <Button
                    variant="primary"
                    onClick={() => void submit()}
                    disabled={!selected || pending}
                >
                    {pending ? t('mods.importing') : t('mods.importAction')}
                </Button>
            </div>
        </Dialog>
    )
}
