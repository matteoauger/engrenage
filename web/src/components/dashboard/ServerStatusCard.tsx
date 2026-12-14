import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { ServerStatusResponse } from '../../api/types'
import { useServerStatusWs } from '../../hooks/statusWs'
import { Chip } from '../ui/Chip'
import type { ChipTone } from '../ui/Chip'
import { useToast } from '../toast'
import { formatUptime } from '../../lib/formatUptime'
import { cn } from '../../lib/cn'
import { Title } from '../ui/Title'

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

/** How long a disconnection must last before the card's "disconnected"
 *  banner appears (short blips stay on the dot alone). */
const OUTAGE_GRACE_MS = 2000

/** The neutral status shown until the first WS frame arrives (the
 *  snapshot is sent immediately on connect, so this is a blink). */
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

/**
 * The dashboard's server card: lifecycle state, uptime, and assigned runner.
 *
 * Everything streams in live over the status WebSocket (shared singleton,
 * see `useServerStatusWs`) — state, assigned version and the boot-time
 * autostart outcome. There is no HTTP status fetch: the stream is the
 * only status source.
 */
export function ServerStatusCard({ title }: { title: string }) {
    const { t } = useTranslation()
    const { push } = useToast()
    const ws = useServerStatusWs()

    // Until the first snapshot arrives (immediately on connect), the card
    // renders the neutral status instead of an empty shell.
    const status = ws.status ?? PENDING_STATUS

    // Boot-time autostart outcome: one toast for a skipped or failed
    // start (info and error respectively). The ref keeps it a once-per-
    // mount edge — `not_attempted` may be observed while the boot task is
    // still running and must not fire, so the toast triggers only when a
    // bad outcome is actually seen.
    const autostartToastedRef = useRef(false)
    useEffect(() => {
        const outcome = status.autostart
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
            detail: status.autostartMessage ?? undefined,
        })
    }, [status.autostart, status.autostartMessage, push, t])

    // Uptime ticks locally: the WS `uptimeMs` is frozen at broadcast time
    // and `receivedAt` seeds the local clock delta. The interval lives
    // here (the displaying component), never in the provider — a
    // provider-wide tick would re-render every consumer. The interval is
    // created once per `running` stretch, not per frame (frames arrive
    // about once a second while running); a fresh frame updates
    // `receivedAt`, which the tick math below reads on the next render.
    const [now, setNow] = useState(() => Date.now())
    useEffect(() => {
        if (status.state !== 'running') return
        const timer = setInterval(() => setNow(Date.now()), 1000)
        return () => clearInterval(timer)
    }, [status.state])
    const liveUptimeMs =
        status.uptimeMs != null
            ? status.uptimeMs +
              Math.max(0, ws.receivedAt !== null ? now - ws.receivedAt : 0)
            : null

    // The "disconnected" note waits out short outages (the initial
    // connect, quick reconnect blips): the dot signals freshness
    // instantly, the banner only appears once an outage outlasts the
    // grace period. The flag is sticky on purpose — the banner condition
    // also requires a live disconnection, so there is nothing to reset
    // when the connection returns.
    const [outage, setOutage] = useState(false)
    useEffect(() => {
        if (ws.connected) return
        const timer = setTimeout(() => setOutage(true), OUTAGE_GRACE_MS)
        return () => clearTimeout(timer)
    }, [ws.connected])

    const state = status.state ?? null
    const stateLabel = state ? t(stateKey(state)) : t('dashboard.checking')
    const detail = status.detail

    return (
        <div className="flex h-full flex-col rounded-lg border bg-surface p-4">
            <div className="flex items-start justify-between gap-2">
                <Title
                    level="h3"
                    className="flex items-center gap-2 text-sm font-medium text-text-muted"
                >
                    {title}
                    {/* Live-feed indicator: the card renders the shared
                        status WS stream, so its freshness matters. */}
                    <span
                        title={
                            ws.connected
                                ? t('dashboard.wsConnected')
                                : t('dashboard.wsDisconnected')
                        }
                        className={cn(
                            'size-1.5 rounded-full',
                            ws.connected ? 'bg-success' : 'bg-danger'
                        )}
                    />
                </Title>
                {state && <Chip tone={STATE_TONE[state]}>{stateLabel}</Chip>}
            </div>

            <div className="mt-2 flex flex-col gap-1 text-sm">
                {status.assignedVersion ? (
                    <span className="text-text-muted">
                        {t('dashboard.serverAssignedVersion', {
                            version: status.assignedVersion,
                        })}
                    </span>
                ) : (
                    <span className="text-text-muted">
                        {t('dashboard.serverNoVersion')}
                    </span>
                )}
                {state === 'running' && liveUptimeMs != null && (
                    <span className="text-text-muted">
                        {t('dashboard.serverUptime', {
                            uptime: formatUptime(liveUptimeMs),
                        })}
                    </span>
                )}
                {state === 'failed' && detail && (
                    <span className="text-xs text-danger">{detail}</span>
                )}
                {state === 'starting' && status.startupWarning && (
                    <span role="status" className="text-xs text-warning">
                        {t('dashboard.serverStartupWarning')}
                    </span>
                )}
            </div>

            {outage && !ws.connected && (
                <span className="mt-2 text-sm text-danger">
                    {t('dashboard.wsDisconnected')}
                </span>
            )}
        </div>
    )
}
