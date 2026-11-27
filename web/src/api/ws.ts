/**
 * Shared WebSocket plumbing: absolute URL building and the common
 * reconnect loop used by both the status and console hooks. One small
 * file — the connector and the URL builder change together.
 */

/** Build an absolute WebSocket URL for a same-origin path. Dev: the Vite
 *  dev server proxies `/api` (with `ws: true`); prod: same-origin. */
export function wsUrl(path: string): string {
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
    return `${protocol}//${window.location.host}${path}`
}

export interface WsHandlers {
    /** The connection is up (first connect or a successful reconnect). */
    onOpen?: () => void
    /** One text frame arrived (binary frames are ignored). */
    onMessage: (data: string) => void
    /** The connection went down; a reconnect attempt is scheduled. */
    onDown?: () => void
}

/** A live, self-reconnecting WebSocket connection. `dispose` is
 *  idempotent and stops the reconnect loop; nothing reconnects after it.
 *  `send` forwards one text frame, dropping it silently while the socket
 *  is not open (the caller cannot do anything with a send error anyway —
 *  the reconnect loop owns recovery). */
export interface WsConnector {
    dispose(): void
    send(data: string): void
}

const RECONNECT_BASE_MS = 500
const RECONNECT_CAP_MS = 10_000

/** Connect to a WebSocket URL with automatic reconnects: exponential
 *  backoff from 0.5 s, capped at 10 s, reset on every successful open.
 *  The disposer stops everything; disposing twice is a no-op.
 *
 *  The initial connect is deferred by one task and cancelled by the
 *  disposer: React StrictMode's simulated unmount runs the cleanup within
 *  the mount's first task, and disposing a socket that is still
 *  CONNECTING aborts the upgrade handshake mid-flight — the dev proxy
 *  logs that as `ws proxy error: ECONNRESET` on every page load. With the
 *  deferral, the first (disposed) pass never opens a socket. */
export function connectWs(url: string, handlers: WsHandlers): WsConnector {
    let disposed = false
    let socket: WebSocket | null = null
    let failures = 0
    let timer: ReturnType<typeof setTimeout> | null = null

    function scheduleReconnect() {
        const delay = Math.min(
            RECONNECT_BASE_MS * 2 ** failures,
            RECONNECT_CAP_MS
        )
        failures += 1
        timer = setTimeout(() => {
            timer = null
            if (!disposed) connect()
        }, delay)
    }

    function connect() {
        socket = new WebSocket(url)
        socket.onopen = () => {
            failures = 0
            handlers.onOpen?.()
        }
        socket.onmessage = (event) => {
            if (typeof event.data === 'string') handlers.onMessage(event.data)
        }
        // Error details are not actionable for the client; the close that
        // follows drives the reconnect loop. Keeping this handler prevents
        // the browser from surfacing an unhandled error event.
        socket.onerror = () => {}
        socket.onclose = () => {
            socket = null
            handlers.onDown?.()
            if (!disposed) scheduleReconnect()
        }
    }

    // One task of grace before the first connection attempt.
    timer = setTimeout(() => {
        timer = null
        if (!disposed) connect()
    })

    return {
        dispose() {
            if (disposed) return
            disposed = true
            if (timer !== null) {
                clearTimeout(timer)
                timer = null
            }
            // A close while disposing fires onclose; the `disposed` guard
            // keeps that from scheduling another attempt.
            if (socket !== null) {
                const closing = socket
                socket = null
                closing.onclose = null
                closing.close()
            }
        },
        send(data: string) {
            if (socket !== null && socket.readyState === WebSocket.OPEN) {
                socket.send(data)
            }
        },
    }
}
