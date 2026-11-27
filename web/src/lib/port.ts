/**
 * Server-port validation, shared by every surface that edits the port.
 * A valid port is a decimal integer in 1..=65535 (0 would ask the OS for
 * a random port the manager could not track).
 */
export function parsePort(raw: string): number | null {
    const trimmed = raw.trim()
    if (!/^\d+$/.test(trimmed)) return null
    const value = Number(trimmed)
    if (value < 1 || value > 65535) return null
    return value
}
