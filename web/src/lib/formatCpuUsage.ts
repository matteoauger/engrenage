/** Normalize Linux per-core process usage against the process's CPU allowance. */
export function formatCpuUsage(
    cpuPercent: number | null | undefined,
    capacityCores: number | null | undefined
): { percent: string; usedCores: string; capacityCores: string } | null {
    if (cpuPercent == null || !Number.isFinite(cpuPercent) || cpuPercent < 0)
        return null
    if (
        capacityCores == null ||
        !Number.isFinite(capacityCores) ||
        capacityCores <= 0
    )
        return null

    return {
        percent: `${Math.min(100, cpuPercent / capacityCores).toFixed(1)}%`,
        usedCores: (cpuPercent / 100).toFixed(2),
        capacityCores: capacityCores.toFixed(2),
    }
}
