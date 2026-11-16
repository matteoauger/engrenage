/** Raw backend release-channel identifiers (see `downloader::Channel`);
 *  deliberately not localized. */
export const CHANNELS = ['stable', 'pre', 'unstable'] as const

export type Channel = (typeof CHANNELS)[number]
