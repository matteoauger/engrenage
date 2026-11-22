import { useEffect, useRef, useState } from 'react'

import { endpoints } from '../api/endpoints'
import { connectWs, wsUrl } from '../api/ws'
import {
    parseConsoleMessage,
    type ConsoleInput,
    type SessionState,
    type StreamKind,
} from '../api/ws-types'

/**
 * The console WebSocket: one connection per console page, driving an
 * xterm terminal. History replay on reconnect is automatic — the server
 * sends the `session` announcement plus the full history again; the
 * terminal is cleared before the replayed history arrives so frames are
 * never duplicated.
 */

export interface ConsoleWsHandlers {
    /** A session lifecycle announcement. `clearFirst` is computed inside
     *  the hook: true when a `started` arrives as the first announcement
     *  of a (re)connection or right after a `stopped` — clearing then
     *  happens *before* the replayed history that immediately follows,
     *  which a `connected`-edge effect would race. */
    onSession(
        state: SessionState,
        startedAt: number | undefined,
        clearFirst: boolean
    ): void
    /** One chunk of replayed history, in order — append verbatim. */
    onHistoryChunk(data: string): void
    /** One chunk of live output — append verbatim. */
    onOutput(stream: StreamKind, data: string): void
    /** A bridge-side error report (the connection stays usable). */
    onError(message: string): void
}

export interface ConsoleWsValue {
    /** Forward one chunk of text to the server's stdin, exactly as
     *  given: completed lines carry their own trailing newline (the
     *  backend writes stdin verbatim). Dropped while disconnected. */
    send(data: string): void
    connected: boolean
}

/** Console WS connection + clear-on-start bookkeeping. Handlers are kept
 *  in a ref so the connection is established once, not per render. */
export function useConsoleWs(handlers: ConsoleWsHandlers): ConsoleWsValue {
    const handlersRef = useRef(handlers)
    // Sync after render (the react-compiler refs rule forbids writing
    // refs during render); the connection effect runs after this one, so
    // no message can arrive against a stale handler set.
    useEffect(() => {
        handlersRef.current = handlers
    })

    const [connected, setConnected] = useState(false)
    const connectorRef = useRef<ReturnType<typeof connectWs> | null>(null)

    // Clear-on-start edge tracking, reset on every (re)connection: the
    // first `started` of a fresh connection clears, and so does a
    // `started` that follows an announced `stopped`.
    const lastAnnouncedRef = useRef<SessionState | null>(null)

    useEffect(() => {
        const connector = connectWs(wsUrl(endpoints.server.wsConsole), {
            onOpen: () => {
                lastAnnouncedRef.current = null
                setConnected(true)
            },
            onMessage: (text) => {
                const message = parseConsoleMessage(text)
                if (message === null) return
                switch (message.type) {
                    case 'session':
                    case 'state': {
                        const clearFirst =
                            message.state === 'started' &&
                            lastAnnouncedRef.current !== 'started'
                        lastAnnouncedRef.current = message.state
                        handlersRef.current.onSession(
                            message.state,
                            message.type === 'session'
                                ? message.startedAt
                                : undefined,
                            clearFirst
                        )
                        break
                    }
                    case 'history':
                        handlersRef.current.onHistoryChunk(message.data)
                        break
                    case 'output':
                        handlersRef.current.onOutput(
                            message.stream,
                            message.data
                        )
                        break
                    case 'error':
                        handlersRef.current.onError(message.message)
                        break
                }
            },
            onDown: () => {
                lastAnnouncedRef.current = null
                setConnected(false)
            },
        })
        connectorRef.current = connector
        return () => {
            connectorRef.current = null
            connector.dispose()
        }
    }, [])

    const send = (data: string) => {
        const input: ConsoleInput = { type: 'input', data }
        connectorRef.current?.send(JSON.stringify(input))
    }

    return { send, connected }
}
