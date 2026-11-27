import { useState } from 'react'

import type { VersionInfo } from '../api/types'
import type { Channel } from '../lib/channels'

/** Owns the linked channel/version draft and derives its effective choice. */
export function useVersionSelection(
    versions: VersionInfo[],
    assigned: string | null
) {
    const [channelOverride, setChannelOverride] = useState<Channel | null>(null)
    const [versionOverride, setVersionOverride] = useState<string | null>(null)

    const assignedRow = assigned
        ? versions.find((version) => version.name === assigned)
        : undefined
    const channel = channelOverride ?? assignedRow?.channel ?? 'stable'
    const newestInChannel =
        versions.find((version) => version.channel === channel)?.name ?? null
    const selectedVersion = versionOverride ?? assigned ?? newestInChannel
    const channelVersions = versions.filter(
        (version) => version.channel === channel
    )
    const selected = versions.find(
        (version) => version.name === selectedVersion
    )

    function onChannelChange(next: Channel) {
        setChannelOverride(next)
        // Keep the version dropdown linked to the channel's newest release.
        const newest = versions.find((version) => version.channel === next)
        setVersionOverride(newest?.name ?? null)
    }

    function reset() {
        setChannelOverride(null)
        setVersionOverride(null)
    }

    return {
        assignedRow,
        channel,
        channelVersions,
        selected,
        selectedVersion,
        onChannelChange,
        onVersionChange: setVersionOverride,
        reset,
    }
}
