import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { useToast } from '../components/toast'
import { ConsoleTerminal } from '../components/console/ConsoleTerminal'
import type { ConsoleTerminalHandle } from '../components/console/ConsoleTerminal'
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
    const termRef = useRef<ConsoleTerminalHandle>(null)
    const [session, setSession] = useState<SessionState | null>(null)

    const ws = useConsoleWs({
        onSession: (state, _startedAt, clearFirst) => {
            setSession(state)
            // A fresh connection (or a start after a stop) is followed
            // immediately by the replayed history: clear first so frames
            // are never duplicated.
            if (clearFirst) termRef.current?.reset()
        },
        onHistoryChunk: (data) => termRef.current?.write(data),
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
                <h1 className="text-2xl font-semibold tracking-tight">
                    {t('console.title')}
                </h1>
                <p className="mt-1 text-sm text-text-muted">
                    {t('console.subtitle')}
                </p>
            </div>

            <div className="mt-4 flex min-h-0 flex-1 flex-col rounded-lg border bg-surface p-2 sm:p-4">
                {!ws.connected && (
                    <div className="flex shrink-0 items-center gap-2 pb-2 text-sm text-text-muted">
                        <span className="relative flex size-2">
                            <span className="absolute inline-flex size-2 animate-ping rounded-full bg-warning/70" />
                            <span className="inline-flex size-2 rounded-full bg-warning" />
                        </span>
                        <span>
                            {t('console.connecting')}
                            <span className="ml-1 text-xs">
                                {t('console.connectingNote')}
                            </span>
                        </span>
                    </div>
                )}

                <div className="relative min-h-0 flex-1">
                    <ConsoleTerminal ref={termRef} onLine={handleLine} />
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
