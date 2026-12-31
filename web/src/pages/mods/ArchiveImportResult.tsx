import { useTranslation } from 'react-i18next'

import type { ArchiveBatchResult } from '../../api/types'
import { Alert } from '../../components/ui/Alert'
import { Title } from '../../components/ui/Title'

export function ArchiveImportResult({
    result,
}: {
    result: ArchiveBatchResult
}) {
    const { t } = useTranslation()
    const partial = result.failures.length > 0 || result.skipped > 0

    return (
        <div className="space-y-3">
            <Alert tone={partial ? 'warning' : 'success'}>
                {t('mods.importResults.summary', {
                    imported: result.imported,
                    skipped: result.skipped,
                    failed: result.failures.length,
                })}
            </Alert>
            {result.failures.length > 0 && (
                <section aria-labelledby="archive-import-failures">
                    <Title
                        id="archive-import-failures"
                        level="h3"
                        className="mb-2 text-sm font-semibold"
                    >
                        {t('mods.importResults.failedFiles')}
                    </Title>
                    <ul className="max-h-56 space-y-2 overflow-y-auto rounded-md border p-3 text-sm">
                        {result.failures.map((failure, index) => (
                            <li
                                key={`${failure.fileName}-${index}`}
                                className="break-all"
                            >
                                <span className="font-medium">
                                    {failure.fileName}
                                </span>
                                <span className="text-text-muted">
                                    {' — '}
                                    {t(
                                        `mods.importResults.reasons.${failure.reason}`
                                    )}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}
        </div>
    )
}
