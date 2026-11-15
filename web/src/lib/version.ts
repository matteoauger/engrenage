/**
 * Vintage Story game-version parsing and comparison in the frontend.
 *
 * Must mirror the Rust `downloader::GameVersion` exactly (semver
 * precedence): `1.22.0-rc.2 < 1.22.0-rc.10 < 1.22.0 < 1.22.1`. Used for
 * the downgrade confirmation in the config page's server version panel.
 */

export interface GameVersion {
    major: number
    minor: number
    patch: number
    /** Pre-release identifiers, e.g. `['rc', 10]` for `1.22.0-rc.10`; a
     *  plain release has `[]`. */
    pre: (string | number)[]
}

/**
 * Parse an upstream version string (`x.y.z` or `x.y.z-tag.N…`). Returns
 * `null` for anything else — same rules as the backend: non-zero major,
 * small minor/patch, no build metadata.
 */
export function parseGameVersion(name: string): GameVersion | null {
    const match = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/.exec(name)
    if (!match) return null

    const major = Number(match[1])
    const minor = Number(match[2])
    const patch = Number(match[3])
    if (major === 0 || minor > 99 || patch > 99) return null
    // Leading zeros are invalid semver for core components too (`01.22.0`).
    for (const part of [match[1], match[2], match[3]]) {
        if (part.length > 1 && part.startsWith('0')) return null
    }

    const pre: (string | number)[] = []
    if (match[4]) {
        for (const identifier of match[4].split('.')) {
            // Empty identifiers are invalid semver (`1.22.0-rc.`).
            if (identifier === '') return null
            // Numeric identifiers must not carry leading zeros (semver).
            if (/^\d+$/.test(identifier)) {
                if (identifier.length > 1 && identifier.startsWith('0')) {
                    return null
                }
                pre.push(Number(identifier))
            } else {
                pre.push(identifier)
            }
        }
    }
    return { major, minor, patch, pre }
}

function comparePrerelease(
    a: (string | number)[],
    b: (string | number)[]
): number {
    // A release outranks every pre-release of the same core version.
    if (a.length === 0 || b.length === 0) return Math.sign(b.length - a.length)

    const length = Math.max(a.length, b.length)
    for (let i = 0; i < length; i++) {
        const left = a[i]
        const right = b[i]
        // A shorter pre-release list sorts first (1.0.0-alpha < 1.0.0-alpha.1).
        if (left === undefined) return -1
        if (right === undefined) return 1

        if (typeof left === 'number' && typeof right === 'number') {
            if (left !== right) return Math.sign(left - right)
        } else if (typeof left === 'string' && typeof right === 'string') {
            if (left !== right) return left < right ? -1 : 1
        } else {
            // Numeric identifiers always sort below alphanumeric ones.
            return typeof left === 'number' ? -1 : 1
        }
    }
    return 0
}

/** Full semver precedence comparison: negative when `a < b`, zero when
 *  equal, positive when `a > b`. */
export function compareGameVersions(a: GameVersion, b: GameVersion): number {
    for (const key of ['major', 'minor', 'patch'] as const) {
        if (a[key] !== b[key]) return Math.sign(a[key] - b[key])
    }
    return comparePrerelease(a.pre, b.pre)
}

/** Convenience wrapper: `compareGameVersions` on parsed names; `null` when
 *  either name does not parse (callers must not guess in that case). */
export function compareVersionNames(a: string, b: string): number | null {
    const left = parseGameVersion(a)
    const right = parseGameVersion(b)
    if (!left || !right) return null
    return compareGameVersions(left, right)
}
