import {
    useEffect,
    useMemo,
    useReducer,
    useRef,
    useState,
    type ReactNode,
} from 'react'

import { endpoints } from '../api/endpoints'
import { connectWs, wsUrl } from '../api/ws'
import { parseStatusMessage, statusFromMessage } from '../api/ws-types'
import {
    StatusWsContext,
    StatusWsLinkContext,
    statusWsReducer,
    type StatusWsSnapshot,
} from './statusWs'

/**
 * The status WebSocket is a singleton for the whole app: this provider is
 * mounted at the authenticated app root and owns the one connection;
 * every consumer reads the same stream through one of two contexts:
 *
 * - `useServerStatusWs` (full subscription) — for components that render
 *   the status, re-rendered on every accepted frame.
 * - `useStatusWsLink` (callback-only) — a stable-unless-disconnected
 *   value whose `snapshot()` returns the latest frame without
 *   subscribing; for components that read the status only inside
 *   callbacks, so the ~1 Hz stream cannot re-render them.
 *
 * The stream is the only status source — the HTTP status route was
 * removed. It carries the full status contract: state fields from the
 * supervisor broadcasts, plus the assignment/autostart extras that the
 * route enriches and converges on a slow tick. `uptimeMs` is frozen at
 * broadcast time; `receivedAt` lets consumers tick it locally
 * (`uptimeMs + (now - receivedAt)`), on a tick owned by the displaying
 * component — a provider-wide tick would re-render every consumer.
 */
export function StatusWsProvider({ children }: { children: ReactNode }) {
    const [state, dispatch] = useReducer(statusWsReducer, {
        status: null,
        receivedAt: null,
    })
    const [connected, setConnected] = useState(false)
    // Latest snapshot, written at event time (inside the WS callbacks,
    // never during render) so `snapshot()` readers always see the
    // freshest accepted frame regardless of render timing.
    const latestRef = useRef<StatusWsSnapshot>({
        status: null,
        receivedAt: null,
    })

    useEffect(() => {
        const connector = connectWs(wsUrl(endpoints.server.wsStatus), {
            onOpen: () => setConnected(true),
            onMessage: (text) => {
                const message = parseStatusMessage(text)
                if (message !== null) {
                    const snapshot: StatusWsSnapshot = {
                        status: statusFromMessage(message),
                        receivedAt: Date.now(),
                    }
                    latestRef.current = snapshot
                    dispatch({ type: 'status', snapshot })
                }
            },
            onDown: () => {
                setConnected(false)
                // Mirror the reducer's reset: keep the status, drop the
                // stale timestamp.
                const snapshot = statusWsReducer(latestRef.current, {
                    type: 'reset',
                })
                latestRef.current = snapshot
                dispatch({ type: 'reset' })
            },
        })
        return () => connector.dispose()
    }, [])

    // The link value is stable between connection edges: callback-only
    // consumers re-render on connect/disconnect, not on every frame.
    const link = useMemo(
        () => ({ connected, snapshot: () => latestRef.current }),
        [connected]
    )

    return (
        <StatusWsLinkContext.Provider value={link}>
            <StatusWsContext.Provider
                value={{
                    status: state.status,
                    receivedAt: state.receivedAt,
                    connected,
                }}
            >
                {children}
            </StatusWsContext.Provider>
        </StatusWsLinkContext.Provider>
    )
}
