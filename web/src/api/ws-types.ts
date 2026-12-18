/**
 * Hand-written mirror of the bridge WebSocket protocol
 * (crates/bridge/src/protocol.rs): serde tags are snake_case, fields are
 * camelCase. Kept in sync manually per AGENTS.md, like the rest of the
 * API client.
 *
 * Parsing is defensive: an unknown `type` tag (or a message missing its
 * fields) yields `null` instead of silently misrouting a frame.
 */

import type { AutostartState, ServerState, ServerStatusResponse } from './types'

/** Lifecycle of a console session (`session` / `state` messages). */
export type SessionState = 'started' | 'stopped'

/** Which output stream a console chunk came from (`stderr` is never
 *  emitted today, but reserved in the protocol). */
export type StreamKind = 'stdout' | 'stderr'

/** A message on the status channel: the only variant is `status`. The
 *  stream is the only status source — the HTTP status route was removed;
 *  every field of the former HTTP contract rides on it. */
export interface StatusMessage {
    type: 'status'
    state: ServerState
    pid?: number
    uptimeMs?: number
    detail?: string
    startupWarning?: boolean
    assignedVersion?: string
    autostart?: AutostartState
    autostartMessage?: string
}

/** A message on the console channel, in emission order: `session` →
 *  ordered `history` chunks terminated by an empty `history` → live
 *  `output` chunks. `state` notices and `error` reports may interleave
 *  with live output. */
export type ConsoleMessage =
    | { type: 'session'; state: SessionState; startedAt?: number }
    | { type: 'history'; data: string }
    | { type: 'output'; stream: StreamKind; data: string }
    | { type: 'state'; state: SessionState }
    | { type: 'error'; message: string }

/** A message from a WebSocket client into the console: one chunk of text
 *  forwarded to the server's stdin exactly as given (the client owns the
 *  line framing — completed lines carry their trailing newline). */
export interface ConsoleInput {
    type: 'input'
    data: string
}

/** The full status carried by the WS stream — mirrors the former HTTP
 *  `ServerStatusResponse` shape (same field names and nullability). */
export type WsStatus = ServerStatusResponse

/**
 * Map a parsed status message onto the status shape consumers know.
 * Absent/`null` extras get their neutral defaults.
 */
export function statusFromMessage(message: StatusMessage): WsStatus {
    return {
        state: message.state,
        assignedVersion: message.assignedVersion ?? null,
        pid: message.pid ?? null,
        uptimeMs: message.uptimeMs ?? null,
        detail: message.detail ?? null,
        startupWarning: message.startupWarning ?? false,
        autostart: message.autostart ?? 'not_attempted',
        autostartMessage: message.autostartMessage ?? null,
    }
}

/** Parse one status frame; `null` for anything not a valid status
 *  message (unknown tag, wrong shape, non-JSON). Optional fields may be
 *  absent or `null` (both read as absent). */
export function parseStatusMessage(text: string): StatusMessage | null {
    const value = parseTagged(text, 'status')
    if (value === null) return null
    if (!isServerState(value.state)) return null
    // Optional fields are validated, not silently dropped (a `null` reads
    // as absent; anything else non-conforming rejects the frame).
    if (!optionalNumber(value.pid)) return null
    if (!optionalNumber(value.uptimeMs)) return null
    if (!optionalString(value.detail)) return null
    if (!optionalBoolean(value.startupWarning)) return null
    if (!optionalString(value.assignedVersion)) return null
    if (value.autostart !== undefined && value.autostart !== null) {
        if (!isAutostartState(value.autostart)) return null
    }
    if (!optionalString(value.autostartMessage)) return null
    return {
        type: 'status',
        state: value.state,
        ...(isNumber(value.pid) ? { pid: value.pid } : {}),
        ...(isNumber(value.uptimeMs) ? { uptimeMs: value.uptimeMs } : {}),
        ...(isString(value.detail) ? { detail: value.detail } : {}),
        ...(isBoolean(value.startupWarning)
            ? { startupWarning: value.startupWarning }
            : {}),
        ...(isString(value.assignedVersion)
            ? { assignedVersion: value.assignedVersion }
            : {}),
        ...(isAutostartState(value.autostart)
            ? { autostart: value.autostart }
            : {}),
        ...(isString(value.autostartMessage)
            ? { autostartMessage: value.autostartMessage }
            : {}),
    }
}

/** `true` when the optional field is absent, `null`, or a string. */
function optionalString(value: unknown): boolean {
    return value === undefined || value === null || isString(value)
}

/** `true` when the optional field is absent, `null`, or a number. */
function optionalNumber(value: unknown): boolean {
    return value === undefined || value === null || isNumber(value)
}

/** `true` when the optional field is absent, `null`, or a boolean. */
function optionalBoolean(value: unknown): boolean {
    return value === undefined || value === null || isBoolean(value)
}

/** Parse one console frame; `null` for anything not a valid console
 *  message (unknown tag, wrong shape, non-JSON). */
export function parseConsoleMessage(text: string): ConsoleMessage | null {
    const value = parseTagged(text)
    if (value === null) return null
    switch (value.type) {
        case 'session':
        case 'state': {
            if (value.state !== 'started' && value.state !== 'stopped')
                return null
            // Optional fields are validated, not silently dropped: a
            // malformed frame must not lose information unnoticed.
            const startedAt = value.startedAt
            if (
                value.type === 'session' &&
                startedAt !== undefined &&
                !isNumber(startedAt)
            ) {
                return null
            }
            return value.type === 'session'
                ? {
                      type: 'session',
                      state: value.state,
                      ...(isNumber(startedAt) ? { startedAt } : {}),
                  }
                : { type: 'state', state: value.state }
        }
        case 'history':
            return isString(value.data)
                ? { type: 'history', data: value.data }
                : null
        case 'output':
            return isString(value.data) &&
                (value.stream === 'stdout' || value.stream === 'stderr')
                ? { type: 'output', stream: value.stream, data: value.data }
                : null
        case 'error':
            return isString(value.message)
                ? { type: 'error', message: value.message }
                : null
        default:
            return null
    }
}

/** Parse a JSON object whose `type` tag we might recognize; `null` on
 *  non-JSON or non-object input (unknown tags are surfaced through the
 *  tagged value, not swallowed here). */
function parseTagged(
    text: string,
    expected?: string
): Record<string, unknown> | null {
    let value: unknown
    try {
        value = JSON.parse(text)
    } catch {
        return null
    }
    if (value === null || typeof value !== 'object') return null
    const record = value as Record<string, unknown>
    if (typeof record.type !== 'string') return null
    if (expected !== undefined && record.type !== expected) return null
    return record
}

function isServerState(value: unknown): value is ServerState {
    return (
        value === 'stopped' ||
        value === 'starting' ||
        value === 'running' ||
        value === 'stopping' ||
        value === 'failed' ||
        value === 'unknown'
    )
}

function isAutostartState(value: unknown): value is AutostartState {
    return (
        value === 'not_attempted' ||
        value === 'started' ||
        value === 'skipped_no_version' ||
        value === 'failed'
    )
}

function isString(value: unknown): value is string {
    return typeof value === 'string'
}

function isNumber(value: unknown): value is number {
    return typeof value === 'number'
}

function isBoolean(value: unknown): value is boolean {
    return typeof value === 'boolean'
}
