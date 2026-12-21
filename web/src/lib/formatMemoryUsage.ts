import { formatResidentMemory } from './formatResidentMemory'

/** Resident memory as a share of the process's effective memory capacity. */
export function formatMemoryUsage(
    residentBytes: number | null | undefined,
    capacityBytes: number | null | undefined
) {
    if (
        residentBytes == null ||
        !Number.isFinite(residentBytes) ||
        residentBytes < 0 ||
        capacityBytes == null ||
        !Number.isFinite(capacityBytes) ||
        capacityBytes <= 0
    )
        return null

    const percent = Math.min(100, (residentBytes / capacityBytes) * 100)
    return {
        percent,
        percentLabel: `${percent.toFixed(1)}%`,
        used: formatResidentMemory(residentBytes),
        capacity: formatResidentMemory(capacityBytes),
    }
}
