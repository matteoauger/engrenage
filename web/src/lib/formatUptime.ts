/** Humanize a server uptime in milliseconds: "2 h 14 m" style short
 *  units (d/h/m/s are widely understood across our locales); seconds are
 *  shown only while under a minute, minutes only under an hour. */
export function formatUptime(ms: number): string {
    if (ms < 1000) return '<1 s'
    const totalSeconds = Math.floor(ms / 1000)
    if (totalSeconds < 60) return `${totalSeconds} s`

    const totalMinutes = Math.floor(totalSeconds / 60)
    if (totalMinutes < 60) return `${totalMinutes} m`

    const totalHours = Math.floor(totalMinutes / 60)
    const minutes = totalMinutes % 60
    if (totalHours < 24) return `${totalHours} h ${minutes} m`

    const days = Math.floor(totalHours / 24)
    const hours = totalHours % 24
    return `${days} d ${hours} h`
}
