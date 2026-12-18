import { useTranslation } from 'react-i18next'
import { useRouteError, isRouteErrorResponse } from 'react-router'

import { Button } from '../components/ui/Button'
import { StatusMessage } from '../components/ui/StatusMessage'

/**
 * Full-page error boundary (root errorElement): rendered when rendering
 * itself fails or a router-level error escapes. Takes over the whole
 * viewport on purpose — the app shell cannot be trusted at that point.
 */
export function ErrorPage() {
    const { t } = useTranslation()
    const error = useRouteError()

    let status = 500
    let message: string = t('errors.generic')

    if (isRouteErrorResponse(error)) {
        // Our own thrown responses carry a controlled statusText; keep it.
        status = error.status
        message = error.statusText || message
    } else if (error instanceof Error) {
        // Unexpected render crash: log for debugging, but never display
        // internals (stack messages, implementation details) in the UI.
        console.error(error)
    }

    return (
        <StatusMessage
            status={status}
            title={status >= 500 ? t('errors.unexpected') : t('errors.request')}
            description={message}
            tone="danger"
            className="h-svh bg-bg p-6"
            descriptionClassName="break-all"
        >
            <Button
                variant="primary"
                onClick={() => window.location.reload()}
                className="mt-2"
            >
                {t('common.reload')}
            </Button>
        </StatusMessage>
    )
}
