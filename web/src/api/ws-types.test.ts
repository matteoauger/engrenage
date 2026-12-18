import { describe, expect, it } from 'vitest'

import {
    parseConsoleMessage,
    parseStatusMessage,
    statusFromMessage,
} from './ws-types'

// The literal JSON shapes below mirror the serde output of
// crates/bridge/src/protocol.rs (snake_case tags, camelCase fields);
// these round-trips are the hand-written client's contract guard.

describe('parseStatusMessage', () => {
    it('parses a full status frame (the enriched stream contract)', () => {
        expect(
            parseStatusMessage(
                '{"type":"status","state":"running","pid":4242,"uptimeMs":12345,"detail":"d","startupWarning":true,"assignedVersion":"1.22.7","autostart":"started"}'
            )
        ).toEqual({
            type: 'status',
            state: 'running',
            pid: 4242,
            uptimeMs: 12345,
            detail: 'd',
            startupWarning: true,
            assignedVersion: '1.22.7',
            autostart: 'started',
        })
    })

    it('reads explicit nulls on optional fields as absent', () => {
        expect(
            parseStatusMessage(
                '{"type":"status","state":"stopped","pid":null,"uptimeMs":null,"detail":null,"assignedVersion":null,"autostart":null,"autostartMessage":null}'
            )
        ).toEqual({ type: 'status', state: 'stopped' })
    })

    it('parses a minimal status frame (optional fields absent)', () => {
        expect(
            parseStatusMessage('{"type":"status","state":"stopped"}')
        ).toEqual({ type: 'status', state: 'stopped' })
    })

    it('rejects unknown type tags', () => {
        expect(parseStatusMessage('{"type":"bogus"}')).toBeNull()
        // A console frame is not a status frame.
        expect(parseStatusMessage('{"type":"history","data":"x"}')).toBeNull()
    })

    it('rejects unknown state and autostart values, and malformed JSON', () => {
        expect(
            parseStatusMessage('{"type":"status","state":"weird"}')
        ).toBeNull()
        expect(
            parseStatusMessage('{"type":"status","autostart":"bogus"}')
        ).toBeNull()
        expect(
            parseStatusMessage('{"type":"status","assignedVersion":42}')
        ).toBeNull()
        expect(
            parseStatusMessage('{"type":"status","startupWarning":"yes"}')
        ).toBeNull()
        expect(parseStatusMessage('not json')).toBeNull()
        expect(parseStatusMessage('{"type":"status"}')).toBeNull()
    })
})

describe('parseConsoleMessage', () => {
    it('parses each variant', () => {
        expect(
            parseConsoleMessage(
                '{"type":"session","state":"started","startedAt":1700000000000}'
            )
        ).toEqual({
            type: 'session',
            state: 'started',
            startedAt: 1700000000000,
        })
        expect(
            parseConsoleMessage('{"type":"history","data":"chunk"}')
        ).toEqual({
            type: 'history',
            data: 'chunk',
        })
        // The empty history chunk terminates a replay — parse it fine.
        expect(parseConsoleMessage('{"type":"history","data":""}')).toEqual({
            type: 'history',
            data: '',
        })
        expect(
            parseConsoleMessage(
                '{"type":"output","stream":"stdout","data":"out"}'
            )
        ).toEqual({ type: 'output', stream: 'stdout', data: 'out' })
        expect(
            parseConsoleMessage('{"type":"state","state":"stopped"}')
        ).toEqual({ type: 'state', state: 'stopped' })
        expect(
            parseConsoleMessage('{"type":"error","message":"boom"}')
        ).toEqual({ type: 'error', message: 'boom' })
    })

    it('rejects unknown type tags and unknown session/stream values', () => {
        expect(parseConsoleMessage('{"type":"bogus"}')).toBeNull()
        // A status frame is not a console frame.
        expect(
            parseConsoleMessage('{"type":"status","state":"running"}')
        ).toBeNull()
        expect(
            parseConsoleMessage('{"type":"session","state":"mid"}')
        ).toBeNull()
        expect(
            parseConsoleMessage(
                '{"type":"output","stream":"stdout2","data":"x"}'
            )
        ).toBeNull()
    })

    it('rejects wrong field shapes', () => {
        expect(parseConsoleMessage('{"type":"history","data":5}')).toBeNull()
        expect(
            parseConsoleMessage('{"type":"error","message":true}')
        ).toBeNull()
        expect(
            parseConsoleMessage(
                '{"type":"session","state":"started","startedAt":"x"}'
            )
        ).toBeNull()
        expect(parseConsoleMessage('not json')).toBeNull()
    })
})

describe('statusFromMessage', () => {
    it('maps the full status with neutral defaults for absent fields', () => {
        expect(
            statusFromMessage({
                type: 'status',
                state: 'running',
                pid: 4242,
                uptimeMs: 12345,
                detail: undefined,
            })
        ).toEqual({
            state: 'running',
            assignedVersion: null,
            pid: 4242,
            uptimeMs: 12345,
            detail: null,
            startupWarning: false,
            autostart: 'not_attempted',
            autostartMessage: null,
        })
        expect(statusFromMessage({ type: 'status', state: 'stopped' })).toEqual(
            {
                state: 'stopped',
                assignedVersion: null,
                pid: null,
                uptimeMs: null,
                detail: null,
                startupWarning: false,
                autostart: 'not_attempted',
                autostartMessage: null,
            }
        )
        // Present extras pass through unchanged.
        expect(
            statusFromMessage({
                type: 'status',
                state: 'stopped',
                assignedVersion: '1.22.7',
                autostart: 'skipped_no_version',
                autostartMessage: undefined,
            })
        ).toEqual({
            state: 'stopped',
            assignedVersion: '1.22.7',
            pid: null,
            uptimeMs: null,
            detail: null,
            startupWarning: false,
            autostart: 'skipped_no_version',
            autostartMessage: null,
        })
    })
})
