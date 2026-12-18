import { createContext, useContext } from 'react'

import type { ServerState } from '../api/types'
import type { WsStatus } from '../api/ws-types'

/**
 * Status WS state machine, contexts and hooks — kept free of JSX so the
 * pure logic is importable from tests and non-component modules
 * (mirrors the toast provider/context split).
 */

/** The accepted-frame payload: last status plus its local clock. */
export interface StatusWsSnapshot {
    /** Last accepted status, `null` until the first frame arrives. */
    status: WsStatus | null
    /** Local clock of the last accepted status, `null` likewise. */
    receivedAt: number | null
}

export type StatusWsState = StatusWsSnapshot

/** Reducer events; the snapshot rides on the action so the reducer stays
 *  pure (testable without clock shims). */
export type StatusWsAction =
    { type: 'status'; snapshot: StatusWsSnapshot } | { type: 'reset' }

export function statusWsReducer(
    state: StatusWsState,
    action: StatusWsAction
): StatusWsState {
    switch (action.type) {
        case 'status':
            return action.snapshot
        // The connection went down: keep the last known status (consumers
        // flag staleness via `connected`), drop the stale timestamp so a
        // ticking consumer cannot run away from a frozen value.
        case 'reset':
            return { status: state.status, receivedAt: null }
    }
}

/** Full subscription: every accepted frame re-renders the consumer. */
export interface StatusWsValue extends StatusWsSnapshot {
    connected: boolean
}

export const StatusWsContext = createContext<StatusWsValue | null>(null)

export function useServerStatusWs(): StatusWsValue {
    const value = useContext(StatusWsContext)
    if (value === null) {
        throw new Error(
            'useServerStatusWs must be used inside a StatusWsProvider'
        )
    }
    return value
}

/**
 * Callback-only access (rerender-defer-reads): the value changes on the
 * connect/disconnect edges only, and `snapshot()` returns the latest
 * accepted frame without subscribing to its changes — the stream pushes
 * roughly one frame per second while the server runs, so a component
 * that reads the status solely inside a callback must not re-render on
 * every frame.
 */
export interface StatusWsLink {
    connected: boolean
    snapshot(): StatusWsSnapshot
}

export const StatusWsLinkContext = createContext<StatusWsLink | null>(null)

export function useStatusWsLink(): StatusWsLink {
    const value = useContext(StatusWsLinkContext)
    if (value === null) {
        throw new Error(
            'useStatusWsLink must be used inside a StatusWsProvider'
        )
    }
    return value
}

/** What a state edge means for the dashboard's transition toasts, or
 *  `null` when the edge is silent. Pure and unit-tested: the card feeds
 *  it the previous observed state and the new one.
 *
 *  - `unknown` carries no information (it can arise from a contended
 *    status read): it never forms an edge and never resets the previous
 *    state a later edge compares against.
 *  - A stop is only ever reached as `running → stopping → stopped` (the
 *    normal path) or directly `running → stopped`; the toast must fire
 *    on both, so it triggers on `stopped` from either. */
export type StatusToastKind = 'started' | 'stopped' | 'failed'

export interface ServerControlAvailability {
    start: boolean
    restart: boolean
    stop: boolean
}

/** Whether each lifecycle action is safe to offer for the observed state.
 *  Stop is available during startup because the spawned process can be
 *  stopped before it reports application readiness. */
export function serverControlAvailability(
    state: ServerState,
    actionPending: boolean
): ServerControlAvailability {
    if (actionPending) {
        return { start: false, restart: false, stop: false }
    }

    return {
        start: state === 'stopped' || state === 'failed',
        restart: state === 'running',
        stop: state === 'starting' || state === 'running',
    }
}

export function statusTransitionToast(
    previous: ServerState | null,
    state: ServerState
): StatusToastKind | null {
    if (previous === null || state === 'unknown') return null
    if (state === 'running' && previous !== 'running') return 'started'
    if (
        state === 'stopped' &&
        (previous === 'running' || previous === 'stopping')
    ) {
        return 'stopped'
    }
    if (state === 'failed' && previous !== 'failed') return 'failed'
    return null
}
