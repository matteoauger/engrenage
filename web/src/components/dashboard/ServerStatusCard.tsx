import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery, useQueryClient } from '@tanstack/react-query'

import { apiGet, apiPost } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { ServerStatusResponse } from '../../api/types'
import { localizeApiError } from '../../api/errors'
import { Button } from '../ui/Button'
import { Chip } from '../ui/Chip'
import type { ChipTone } from '../ui/Chip'
import { ConfirmDialog } from '../ConfirmDialog'
import { useToast } from '../toast'
import { formatUptime } from '../../lib/formatUptime'

const STATE_TONE: Record<ServerStatusResponse['state'], ChipTone> = {
    stopped: 'neutral',
    starting: 'warning',
    running: 'success',
    stopping: 'warning',
    failed: 'danger',
    unknown: 'neutral',
}

const stateKey = (state: ServerStatusResponse['state']) =>
    `dashboard.serverStates.${state}`

/** The dashboard's server card: lifecycle state, uptime and the
 *  Start / Restart / Stop actions (stop and restart confirm first). */
export function ServerStatusCard({ title }: { title: string }) {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()

    const status = useQuery({
        queryKey: ['server-status'],
        queryFn: () => apiGet<ServerStatusResponse>(endpoints.server.status),
        // Fresh while a phase is in flight (starting/stopping flip quickly),
        // calm otherwise.
        refetchInterval: (query) =>
            query.state.data?.state === 'starting' ||
            query.state.data?.state === 'stopping'
                ? 1000
                : 3000,
    })

    // Transition toasts: a ref supplies the edge; a page load starts from a
    // clean slate (no toast for the state that was already true).
    const lastState = useRef<ServerStatusResponse['state'] | null>(null)
    useEffect(() => {
        const state = status.data?.state ?? null
        if (state === null || state === lastState.current) return
        const previous = lastState.current
        lastState.current = state

        if (previous !== null && state === 'running') {
            push({ variant: 'success', title: t('dashboard.serverStartToast') })
        } else if (previous === 'running' && state === 'stopped') {
            push({ variant: 'success', title: t('dashboard.serverStopToast') })
        } else if (previous !== null && state === 'failed') {
            push({ variant: 'error', title: t('dashboard.serverFailedToast') })
        }
    }, [status.data?.state, push, t])

    // Boot-time autostart outcome: one toast for a skipped or failed
    // start (info and error respectively). The ref keeps it a once-per-
    // mount edge — `not_attempted` may be observed while the boot task is
    // still running and must not fire, so the toast triggers only when a
    // bad outcome is actually seen.
    const autostartToastedRef = useRef(false)
    useEffect(() => {
        const outcome = status.data?.autostart
        if (
            !outcome ||
            autostartToastedRef.current ||
            (outcome !== 'skipped_no_version' && outcome !== 'failed')
        ) {
            return
        }
        autostartToastedRef.current = true
        push({
            variant: outcome === 'failed' ? 'error' : 'info',
            title:
                outcome === 'failed'
                    ? t('dashboard.autostartFailedToast')
                    : t('dashboard.autostartSkippedToast'),
            detail: status.data?.autostartMessage ?? undefined,
        })
    }, [status.data?.autostart, status.data?.autostartMessage, push, t])

    const [actionPending, setActionPending] = useState<
        'start' | 'stop' | 'restart' | null
    >(null)
    const [confirm, setConfirm] = useState<'stop' | 'restart' | null>(null)

    const state = status.data?.state ?? null
    const busy =
        actionPending !== null || state === 'starting' || state === 'stopping'
    const canStart = state === 'stopped' || state === 'failed'
    const canControl = state === 'running'

    async function runAction(action: 'start' | 'stop' | 'restart') {
        setActionPending(action)
        try {
            await apiPost<ServerStatusResponse>(
                endpoints.server[action],
                undefined
            )
            await queryClient.invalidateQueries({ queryKey: ['server-status'] })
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

    const stateLabel = state ? t(stateKey(state)) : t('dashboard.checking')
    const detail = status.data?.detail

    return (
        <div className="flex h-full flex-col rounded-lg border bg-surface p-4">
            <div className="flex items-start justify-between gap-2">
                <h3 className="text-sm font-medium text-text-muted">{title}</h3>
                {state && <Chip tone={STATE_TONE[state]}>{stateLabel}</Chip>}
            </div>

            <div className="mt-2 flex flex-col gap-1 text-sm">
                {status.data?.assignedVersion ? (
                    <span className="text-text-muted">
                        {t('dashboard.serverAssignedVersion', {
                            version: status.data.assignedVersion,
                        })}
                    </span>
                ) : (
                    <span className="text-text-muted">
                        {t('dashboard.serverNoVersion')}
                    </span>
                )}
                {state === 'running' && status.data?.uptimeMs != null && (
                    <span className="text-text-muted">
                        {t('dashboard.serverUptime', {
                            uptime: formatUptime(status.data.uptimeMs),
                        })}
                    </span>
                )}
                {state === 'failed' && detail && (
                    <span className="text-xs text-danger">{detail}</span>
                )}
            </div>

            <div className="mt-auto flex flex-wrap justify-end gap-2 pt-4">
                <Button
                    variant="primary"
                    disabled={!canStart || busy}
                    onClick={() => void runAction('start')}
                >
                    {t('dashboard.serverStart')}
                </Button>
                <Button
                    variant="secondary"
                    disabled={!canControl || busy}
                    onClick={() => setConfirm('restart')}
                >
                    {t('dashboard.serverRestart')}
                </Button>
                <Button
                    variant="danger"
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

            {status.isError && actionPending === null && state === null && (
                <span className="mt-2 text-sm text-danger">
                    {t('dashboard.unknownError')}
                </span>
            )}
        </div>
    )
}
