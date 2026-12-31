import type { ModManifest } from '../../api/types'

export const COMPATIBILITY_MAX_AGE_SECONDS = 15 * 60

export function isCompatibilityStale(
    manifest: Pick<ModManifest, 'check' | 'checkUnavailable'> | undefined,
    now = Date.now() / 1000
) {
    return (
        !manifest?.check ||
        manifest.checkUnavailable === true ||
        manifest.check.stale ||
        now - manifest.check.checkedAt > COMPATIBILITY_MAX_AGE_SECONDS
    )
}
