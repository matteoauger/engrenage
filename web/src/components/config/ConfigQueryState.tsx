import { useTranslation } from 'react-i18next'

import { Alert } from '../ui/Alert'
import { Button } from '../ui/Button'

/** Inline loading/retry states for configuration data that gates a panel. */
export function ConfigQueryState({
    pending,
    error,
    onRetry,
}: {
    pending: boolean
    error: boolean
    onRetry: () => void
}) {
    const { t } = useTranslation()

    if (error) {
        return (
            <div className="flex flex-col items-start gap-3">
                <Alert tone="danger">{t('common.loadFailed')}</Alert>
                <Button variant="ghost" onClick={onRetry}>
                    {t('common.retry')}
                </Button>
            </div>
        )
    }

    if (pending) {
        return (
            <p role="status" className="text-sm text-text-muted">
                {t('common.loading')}
            </p>
        )
    }

    return null
}
