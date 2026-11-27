/** Clamp a listbox's active index as dynamic options are added or removed. */
export function safeActiveIndex(index: number, optionCount: number): number {
    if (optionCount === 0) return -1
    return Math.min(Math.max(index, 0), optionCount - 1)
}
