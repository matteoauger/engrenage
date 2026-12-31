import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import { apiUpload } from '../../api/client'
import { localizeApiError } from '../../api/errors'
import { endpoints } from '../../api/endpoints'
import type { ModOperation } from '../../api/types'
import { Alert } from '../../components/ui/Alert'
import { Button } from '../../components/ui/Button'
import { Dialog } from '../../components/ui/Dialog'
import { ArchiveImportResult } from './ArchiveImportResult'

const MAX_UPLOAD_BYTES = 64 * 1024 * 1024
const MAX_UPLOAD_FILES = 500
const MAX_UPLOAD_TOTAL_BYTES = 128 * 1024 * 1024

export function UploadLocalModDialog({
    open,
    version,
    revision,
    operation,
    onClose,
    onStarted,
}: {
    open: boolean
    version: string
    revision: number
    operation?: ModOperation
    onClose: () => void
    onStarted: (operation: ModOperation) => void
}) {
    const { t } = useTranslation()
    const [files, setFiles] = useState<File[]>([])
    const [pending, setPending] = useState(false)
    const [error, setError] = useState<string | null>(null)
    const fileErrors = files.map((file) =>
        !file.name.toLowerCase().endsWith('.zip')
            ? t('mods.upload.zipOnly')
            : file.size > MAX_UPLOAD_BYTES
              ? t('mods.upload.tooLarge')
              : null
    )
    const selectionError =
        files.length > MAX_UPLOAD_FILES
            ? t('mods.upload.tooMany')
            : files.reduce((total, file) => total + file.size, 0) >
                MAX_UPLOAD_TOTAL_BYTES
              ? t('mods.upload.batchTooLarge')
              : null
    const hasErrors = !!selectionError || fileErrors.some(Boolean)
    const operationRunning =
        operation?.state === 'queued' || operation?.state === 'running'
    const finished =
        operation?.state === 'done' || operation?.state === 'failed'

    async function upload() {
        if (files.length === 0 || hasErrors || pending) return
        setPending(true)
        setError(null)
        const form = new FormData()
        form.set('expectedRevision', String(revision))
        files.forEach((file) => {
            form.append('file', file)
        })
        try {
            const operation = await apiUpload<ModOperation>(
                endpoints.mods.upload(version),
                form
            )
            onStarted(operation)
        } catch (reason) {
            setError(localizeApiError(t, reason))
        } finally {
            setPending(false)
        }
    }

    return (
        <Dialog
            open={open}
            title={t('mods.upload.title')}
            description={t('mods.upload.description')}
            closeLabel={t('common.close')}
            onClose={() => {
                if (!pending) onClose()
            }}
            size="md"
        >
            <div className="space-y-4">
                {operationRunning ? (
                    <p
                        role="status"
                        className="flex items-center gap-3 text-sm"
                    >
                        <span className="size-3 animate-pulse rounded-full bg-accent" />
                        {t('mods.upload.uploading')} ·{' '}
                        {(operation.bytes / 1048576).toFixed(1)} MB
                    </p>
                ) : operation?.state === 'done' && operation.archiveResult ? (
                    <ArchiveImportResult result={operation.archiveResult} />
                ) : operation?.state === 'failed' ? (
                    <Alert tone="danger">
                        {t(
                            `mods.operationErrors.${operation.error ?? 'unknown'}`
                        )}
                    </Alert>
                ) : (
                    <>
                        <label className="block space-y-1 text-sm font-medium">
                            <span>{t('mods.upload.file')}</span>
                            <input
                                type="file"
                                multiple
                                accept=".zip,application/zip"
                                disabled={pending}
                                onChange={(event) =>
                                    setFiles(
                                        Array.from(event.target.files ?? [])
                                    )
                                }
                                className="block w-full text-sm text-text-muted file:mr-3 file:rounded-md file:border file:bg-surface file:px-3 file:py-2 file:text-text"
                            />
                        </label>
                        {selectionError && (
                            <Alert tone="danger">{selectionError}</Alert>
                        )}
                        {files.map((file, index) => (
                            <div
                                key={`${file.name}-${file.lastModified}-${index}`}
                                className="space-y-2 rounded-md border border-border p-3"
                            >
                                <p className="text-sm text-text-muted">
                                    {file.name} ·{' '}
                                    {(file.size / 1048576).toFixed(1)} MB
                                </p>
                                {fileErrors[index] && (
                                    <Alert tone="danger">
                                        {fileErrors[index]}
                                    </Alert>
                                )}
                            </div>
                        ))}
                        {error && <Alert tone="danger">{error}</Alert>}
                    </>
                )}
                <div className="flex justify-end gap-2">
                    <Button
                        variant="secondary"
                        disabled={pending || operationRunning}
                        onClick={onClose}
                    >
                        {finished ? t('common.close') : t('common.cancel')}
                    </Button>
                    {!operation && (
                        <Button
                            variant="primary"
                            disabled={
                                files.length === 0 || hasErrors || pending
                            }
                            aria-busy={pending}
                            onClick={() => void upload()}
                        >
                            {pending
                                ? t('mods.upload.uploading')
                                : t('mods.upload.submit')}
                        </Button>
                    )}
                </div>
            </div>
        </Dialog>
    )
}
