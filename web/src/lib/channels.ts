import type { VersionChannel } from '../api/types'

/** Raw backend release-channel identifiers (see `downloader::Channel`);
 *  deliberately not localized. */
export const CHANNELS = [
    'stable',
    'pre',
    'unstable',
] as const satisfies readonly VersionChannel[]

export type Channel = VersionChannel
