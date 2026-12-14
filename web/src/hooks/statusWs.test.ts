import { describe, expect, it } from 'vitest'

import {
    serverControlAvailability,
    statusTransitionToast,
    statusWsReducer,
    type StatusWsAction,
    type StatusWsState,
} from './statusWs'

const initial: StatusWsState = { status: null, receivedAt: null }

const ws = {
    state: 'running',
    assignedVersion: '1.22.7',
    pid: 4242,
    uptimeMs: 12345,
    detail: null,
    startupWarning: false,
    autostart: 'not_attempted',
    autostartMessage: null,
} as const

const at = (t: number): StatusWsAction => ({
    type: 'status',
    snapshot: { status: ws, receivedAt: t },
})

describe('statusWsReducer', () => {
    it('accepts the first status frame', () => {
        expect(statusWsReducer(initial, at(1000))).toEqual({
            status: ws,
            receivedAt: 1000,
        })
    })

    it('replaces the status and timestamp on each frame', () => {
        const first = statusWsReducer(initial, at(1000))
        const next = statusWsReducer(first, {
            type: 'status',
            snapshot: {
                status: { ...ws, state: 'stopped', pid: null, uptimeMs: null },
                receivedAt: 2000,
            },
        })
        expect(next.status?.state).toBe('stopped')
        expect(next.receivedAt).toBe(2000)
    })

    it('keeps the last status on reset but drops the stale timestamp', () => {
        const first = statusWsReducer(initial, at(1000))
        expect(statusWsReducer(first, { type: 'reset' })).toEqual({
            status: ws,
            receivedAt: null,
        })
        // Reset on the empty state is a no-op.
        expect(statusWsReducer(initial, { type: 'reset' })).toEqual(initial)
    })
})

describe('statusTransitionToast', () => {
    it('stays silent on load and on information-less edges', () => {
        // First observation: no toast for the state that was already true.
        expect(statusTransitionToast(null, 'stopped')).toBeNull()
        expect(statusTransitionToast(null, 'running')).toBeNull()
        // `unknown` carries no information, from any previous state.
        for (const previous of [
            null,
            'stopped',
            'starting',
            'running',
            'stopping',
            'failed',
        ] as const) {
            expect(statusTransitionToast(previous, 'unknown')).toBeNull()
        }
    })

    it('fires the start toast on any edge into running', () => {
        expect(statusTransitionToast('stopped', 'running')).toBe('started')
        expect(statusTransitionToast('starting', 'running')).toBe('started')
        // A restart passes through stopping/starting before running again.
        expect(statusTransitionToast('starting', 'running')).toBe('started')
        // Already running: no edge, no toast.
        expect(statusTransitionToast('running', 'running')).toBeNull()
    })

    it('fires the stop toast through the normal stopping path', () => {
        expect(statusTransitionToast('running', 'stopping')).toBeNull()
        expect(statusTransitionToast('stopping', 'stopped')).toBe('stopped')
        // An instant stop may skip the stopping broadcast entirely.
        expect(statusTransitionToast('running', 'stopped')).toBe('stopped')
        // An aborted start is not a stop the user made.
        expect(statusTransitionToast('starting', 'stopped')).toBeNull()
    })

    it('fires the failed toast on any edge into failed', () => {
        expect(statusTransitionToast('running', 'failed')).toBe('failed')
        expect(statusTransitionToast('stopped', 'failed')).toBe('failed')
        // Staying failed is not a new edge.
        expect(statusTransitionToast('failed', 'failed')).toBeNull()
        // The failure is already reported once: converging to stopped is
        // silent (the supervisor observed the same exit).
        expect(statusTransitionToast('failed', 'stopped')).toBeNull()
    })
})

describe('serverControlAvailability', () => {
    it('allows stopping an initializing process before it is ready', () => {
        expect(serverControlAvailability('starting', false)).toEqual({
            start: false,
            restart: false,
            stop: true,
        })
    })

    it('does not allow lifecycle actions while another action is pending', () => {
        expect(serverControlAvailability('starting', true)).toEqual({
            start: false,
            restart: false,
            stop: false,
        })
    })
})
