export function formatResidentMemory(bytes: number | null | undefined) {
    if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return '—'
    const mib = bytes / 1024 / 1024
    if (mib >= 1024) {
        const gib = mib / 1024
        return `${new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(gib)} GiB`
    }
    return `${new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(mib)} MiB`
}
