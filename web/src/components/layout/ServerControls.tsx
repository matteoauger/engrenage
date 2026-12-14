import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { apiPost } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { ServerStatusResponse } from '../../api/types'
import { localizeApiError } from '../../api/errors'
import { statusTransitionToast, useServerStatusWs } from '../../hooks/statusWs'
import { ConfirmDialog } from '../ConfirmDialog'
import { useToast } from '../toast'
import { Button } from '../ui/Button'

const PENDING_STATUS: ServerStatusResponse = {
    state: 'unknown',
    assignedVersion: null,
    pid: null,
    uptimeMs: null,
    detail: null,
    startupWarning: false,
    autostart: 'not_attempted',
    autostartMessage: null,
}

/** Server lifecycle actions available throughout the authenticated app shell. */
export function ServerControls() {
    const { t } = useTranslation()
    const { push } = useToast()
    const ws = useServerStatusWs()
    const status = ws.status ?? PENDING_STATUS

    const lastState = useRef<ServerStatusResponse['state'] | null>(null)
    useEffect(() => {
        const state = status.state
        if (state === 'unknown') return
        const previous = lastState.current
        lastState.current = state

        switch (statusTransitionToast(previous, state)) {
            case 'started':
                push({
                    variant: 'success',
                    title: t('dashboard.serverStartToast'),
                })
                break
            case 'stopped':
                push({
                    variant: 'success',
                    title: t('dashboard.serverStopToast'),
                })
                break
            case 'failed':
                push({
                    variant: 'error',
                    title: t('dashboard.serverFailedToast'),
                })
                break
        }
    }, [status.state, push, t])

    const [actionPending, setActionPending] = useState<
        'start' | 'stop' | 'restart' | null
    >(null)
    const [confirm, setConfirm] = useState<'stop' | 'restart' | null>(null)

    const state = status.state
    const busy =
        actionPending !== null || state === 'starting' || state === 'stopping'
    const canStart = state === 'stopped' || state === 'failed'
    const canControl = state === 'running'

    async function runAction(action: 'start' | 'stop' | 'restart') {
        setActionPending(action)
        try {
            // The status stream remains authoritative for lifecycle state.
            await apiPost<ServerStatusResponse>(
                endpoints.server[action],
                undefined
            )
        } catch (err) {
            push({
                variant: 'error',
                title: t('dashboard.serverActionErrorToast'),
                detail: localizeApiError(t, err),
            })
        } finally {
            setActionPending(null)
        }
    }

    return (
        <>
            <div className="flex shrink-0 items-center gap-1 sm:gap-2">
                <Button
                    variant="primary"
                    size="sm"
                    disabled={!canStart || busy}
                    onClick={() => void runAction('start')}
                >
                    {t('dashboard.serverStart')}
                </Button>
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={!canControl || busy}
                    onClick={() => setConfirm('restart')}
                >
                    {t('dashboard.serverRestart')}
                </Button>
                <Button
                    variant="danger"
                    size="sm"
                    disabled={!canControl || busy}
                    onClick={() => setConfirm('stop')}
                >
                    {t('dashboard.serverStop')}
                </Button>
            </div>

            <ConfirmDialog
                open={confirm === 'stop'}
                title={t('dashboard.serverConfirmStopTitle')}
                body={t('dashboard.serverConfirmStopBody')}
                confirmLabel={t('dashboard.serverStop')}
                cancelLabel={t('common.cancel')}
                tone="danger"
                onConfirm={() => {
                    setConfirm(null)
                    void runAction('stop')
                }}
                onCancel={() => setConfirm(null)}
            />
            <ConfirmDialog
                open={confirm === 'restart'}
                title={t('dashboard.serverConfirmRestartTitle')}
                body={t('dashboard.serverConfirmRestartBody')}
                confirmLabel={t('dashboard.serverRestart')}
                cancelLabel={t('common.cancel')}
                onConfirm={() => {
                    setConfirm(null)
                    void runAction('restart')
                }}
                onCancel={() => setConfirm(null)}
            />
        </>
    )
}
