import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery } from '@tanstack/react-query'

import { apiGet } from '../api/client'
import { endpoints } from '../api/endpoints'
import type { SettingsResponse } from '../api/types'
import { useToast } from '../components/toast'
import { ConsoleTerminal } from '../components/console/ConsoleTerminal'
import { Title } from '../components/ui/Title'
import type { ConsoleTerminalHandle } from '../components/console/ConsoleTerminal'
import { useServerStatusWs } from '../hooks/statusWs'
import { useConsoleWs } from '../hooks/useConsoleWs'
import type { SessionState } from '../api/ws-types'

/**
 * The interactive server console: xterm over the console WebSocket. The
 * terminal receives the session's history replay on every (re)connect and
 * live output afterwards; input lines go to the server's stdin with the
 * local line editor owning echo and editing.
 */
export function ConsolePage() {
    const { t } = useTranslation()
    const { push } = useToast()
    const statusWs = useServerStatusWs()
    const termRef = useRef<ConsoleTerminalHandle>(null)
    const [session, setSession] = useState<SessionState | null>(null)
    const settingsQuery = useQuery({
        queryKey: ['settings'],
        queryFn: () => apiGet<SettingsResponse>(endpoints.settings),
    })

    const ws = useConsoleWs({
        onSession: (state, _startedAt, clearFirst) => {
            setSession(state)
            // A fresh connection (or a start after a stop) is followed
            // immediately by the replayed history: clear first so frames
            // are never duplicated.
            if (clearFirst) termRef.current?.reset()
        },
        onHistoryChunk: (data) => {
            if (data === '') {
                termRef.current?.flushOutput()
            } else {
                termRef.current?.write(data)
            }
        },
        onOutput: (_stream, data) => termRef.current?.write(data),
        onError: (message) => {
            push({
                variant: 'error',
                title: t('console.errorToast'),
                detail: message,
            })
        },
    })

    // The line editor owns echo/editing; this side only adds the framing
    // newline the server's stdin expects.
    const handleLine = (line: string) => ws.send(line + '\n')

    return (
        <div className="flex h-full min-h-0 flex-col">
            <div className="shrink-0">
                <Title level="h1">{t('console.title')}</Title>
                <Title level="sub" className="mt-1">
                    {t('console.subtitle')}
                </Title>
            </div>

            <div className="mt-4 flex min-h-0 flex-1 flex-col rounded-lg border bg-surface p-2 sm:p-4">
                <div className="mb-2 flex shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b pb-2 text-sm">
                    <div className="flex items-center gap-2 text-text-muted">
                        <span
                            className={
                                ws.connected
                                    ? 'size-2 rounded-full bg-success'
                                    : 'size-2 animate-pulse rounded-full bg-warning motion-reduce:animate-none'
                            }
                        />
                        <span>
                            {ws.connected
                                ? t('console.connected')
                                : t('console.connecting')}
                        </span>
                        {!ws.connected && (
                            <span className="text-xs">
                                {t('console.connectingNote')}
                            </span>
                        )}
                    </div>
                    {statusWs.status?.state === 'starting' ? (
                        <span
                            role={
                                statusWs.status.startupWarning
                                    ? 'status'
                                    : undefined
                            }
                            aria-live={
                                statusWs.status.startupWarning
                                    ? 'polite'
                                    : undefined
                            }
                            className={
                                statusWs.status.startupWarning
                                    ? 'text-xs text-warning'
                                    : 'text-xs text-text-muted'
                            }
                        >
                            {statusWs.status.startupWarning
                                ? t('console.startupWarning')
                                : t('console.initializing')}
                        </span>
                    ) : statusWs.status?.state === 'running' ? (
                        <span className="text-xs text-success">
                            {t('console.ready')}
                        </span>
                    ) : null}
                </div>

                <div className="relative min-h-0 flex-1">
                    <ConsoleTerminal
                        ref={termRef}
                        onLine={handleLine}
                        palette={
                            settingsQuery.data?.consolePalette ?? 'default'
                        }
                    />
                    {ws.connected && session === 'stopped' && (
                        <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-1 rounded bg-surface/80 text-center">
                            <p className="font-medium">
                                {t('console.notRunning')}
                            </p>
                            <p className="text-sm text-text-muted">
                                {t('console.notRunningHint')}
                            </p>
                        </div>
                    )}
                </div>
            </div>
        </div>
    )
}
