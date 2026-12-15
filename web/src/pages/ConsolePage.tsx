import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery } from '@tanstack/react-query'

import { apiGet } from '../api/client'
import { endpoints } from '../api/endpoints'
import type { PlayerInfo, PlayersResponse } from '../api/types'
import { useToast } from '../components/toast'
import { ConsoleCommandAutocomplete } from '../components/console/ConsoleCommandAutocomplete'
import { ConsoleTerminal } from '../components/console/ConsoleTerminal'
import { Button } from '../components/ui/Button'
import { Form } from '../components/ui/form/Form'
import { Title } from '../components/ui/Title'
import type { ConsoleTerminalHandle } from '../components/console/ConsoleTerminal'
import { useServerStatusWs } from '../hooks/statusWs'
import { useConsoleWs } from '../hooks/useConsoleWs'
import type { SessionState } from '../api/ws-types'

const EMPTY_PLAYERS: PlayerInfo[] = []
const MAX_COMMAND_HISTORY = 100

/**
 * The interactive server console: xterm over the console WebSocket. The
 * terminal receives the session's history replay on every (re)connect and
 * live output afterwards; a separate command field sends lines to the
 * server's stdin.
 */
export function ConsolePage() {
    const { t } = useTranslation()
    const { push } = useToast()
    const statusWs = useServerStatusWs()
    const termRef = useRef<ConsoleTerminalHandle>(null)
    const [session, setSession] = useState<SessionState | null>(null)
    const [command, setCommand] = useState('')
    const commandHistoryRef = useRef<string[]>([])
    const historyPositionRef = useRef<number | null>(null)
    const historyDraftRef = useRef('')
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

    const canSend = ws.connected && session === 'started'
    const playersQuery = useQuery({
        queryKey: ['players'],
        queryFn: () => apiGet<PlayersResponse>(endpoints.players.list),
        enabled: canSend,
        refetchInterval: canSend ? 3_000 : false,
        refetchIntervalInBackground: false,
        retry: 1,
    })
    const players = playersQuery.data?.players ?? EMPTY_PLAYERS

    function handleCommandChange(value: string) {
        historyPositionRef.current = null
        historyDraftRef.current = ''
        setCommand(value)
    }

    function navigateCommandHistory(direction: 'older' | 'newer') {
        const history = commandHistoryRef.current
        if (history.length === 0) return

        const currentPosition = historyPositionRef.current
        if (direction === 'older') {
            if (currentPosition === null) {
                historyDraftRef.current = command
                historyPositionRef.current = history.length - 1
            } else {
                historyPositionRef.current = Math.max(0, currentPosition - 1)
            }
            setCommand(history[historyPositionRef.current])
            return
        }

        if (currentPosition === null) return
        if (currentPosition >= history.length - 1) {
            historyPositionRef.current = null
            setCommand(historyDraftRef.current)
            historyDraftRef.current = ''
            return
        }
        historyPositionRef.current = currentPosition + 1
        setCommand(history[currentPosition + 1])
    }

    function handleCommandSubmit() {
        if (!canSend || command.trim() === '') return

        commandHistoryRef.current = [
            ...commandHistoryRef.current,
            command,
        ].slice(-MAX_COMMAND_HISTORY)
        historyPositionRef.current = null
        historyDraftRef.current = ''
        termRef.current?.echoInput(command)
        ws.send(command + '\n')
        setCommand('')
    }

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
                    <ConsoleTerminal ref={termRef} />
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
                <Form onSubmit={handleCommandSubmit} className="mt-3 shrink-0">
                    <div className="flex min-w-0 items-end gap-2">
                        <ConsoleCommandAutocomplete
                            value={command}
                            players={players}
                            disabled={!canSend}
                            onChange={handleCommandChange}
                            onHistoryNavigate={navigateCommandHistory}
                        />
                        <Button
                            type="submit"
                            variant="primary"
                            disabled={!canSend || command.trim() === ''}
                        >
                            {t('console.send')}
                        </Button>
                    </div>
                </Form>
                {canSend && (
                    <p className="mt-1 text-xs text-text-muted">
                        {t('console.autocomplete.keyboardHint')}
                    </p>
                )}
            </div>
        </div>
    )
}
