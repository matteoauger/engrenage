export type SortDirection = 'ascending' | 'descending'

const NUMERIC_SERVER_DATE =
    /^(\d{1,4})([./-])(\d{1,2})\2(\d{1,4})(?:,?\s+(\d{1,2}):(\d{2})(?::(\d{2}))?(?:\s*(AM|PM))?)?$/i

/**
 * Parse the numeric DateTime strings observed in Vintage Story player data.
 * Slash-separated dates use the observed month/day/year format; dot and
 * dash-separated dates use day/month/year. ISO and other standard JS date
 * strings fall back to `Date.parse`.
 */
export function parseServerDate(value: string): number | null {
    const text = value.trim()
    const match = NUMERIC_SERVER_DATE.exec(text)
    if (match) {
        const first = Number(match[1])
        const separator = match[2]
        const second = Number(match[3])
        const third = Number(match[4])

        let year: number
        let month: number
        let day: number
        if (match[1].length === 4) {
            year = first
            month = second
            day = third
        } else {
            if (match[4].length !== 4) return null
            year = third
            if (first > 12) {
                day = first
                month = second
            } else if (second > 12) {
                month = first
                day = second
            } else if (separator === '/') {
                month = first
                day = second
            } else {
                day = first
                month = second
            }
        }

        let hour = Number(match[5] ?? 0)
        const minute = Number(match[6] ?? 0)
        const secondOfMinute = Number(match[7] ?? 0)
        const meridiem = match[8]?.toUpperCase()
        if (meridiem) {
            if (hour < 1 || hour > 12) return null
            hour = (hour % 12) + (meridiem === 'PM' ? 12 : 0)
        } else if (hour > 23) {
            return null
        }

        if (
            year < 1000 ||
            month < 1 ||
            month > 12 ||
            day < 1 ||
            day > 31 ||
            minute > 59 ||
            secondOfMinute > 59
        ) {
            return null
        }

        const timestamp = Date.UTC(
            year,
            month - 1,
            day,
            hour,
            minute,
            secondOfMinute
        )
        const normalized = new Date(timestamp)
        if (
            normalized.getUTCFullYear() !== year ||
            normalized.getUTCMonth() !== month - 1 ||
            normalized.getUTCDate() !== day
        ) {
            return null
        }
        return timestamp
    }

    const fallbackTimestamp = Date.parse(text)
    return Number.isNaN(fallbackTimestamp) ? null : fallbackTimestamp
}

/**
 * Sort server-formatted last-joined values chronologically when their date
 * format is recognized, falling back to localized text ordering otherwise.
 * Empty and unparseable values stay after parseable dates in either direction.
 */
export function compareLastJoined(
    left: string | null | undefined,
    right: string | null | undefined,
    collator: Intl.Collator,
    direction: SortDirection
): number {
    const leftText = left?.trim() || null
    const rightText = right?.trim() || null

    if (leftText === null) return rightText === null ? 0 : 1
    if (rightText === null) return -1

    const leftDate = parseServerDate(leftText)
    const rightDate = parseServerDate(rightText)
    if (leftDate !== null && rightDate !== null) {
        const comparison = leftDate - rightDate
        return direction === 'ascending' ? comparison : -comparison
    }
    if (leftDate !== null) return -1
    if (rightDate !== null) return 1

    const comparison = collator.compare(leftText, rightText)
    return direction === 'ascending' ? comparison : -comparison
}

export function compareNullableText(
    left: string | null | undefined,
    right: string | null | undefined,
    collator: Intl.Collator,
    direction: SortDirection
): number {
    const leftValue = left?.trim() || null
    const rightValue = right?.trim() || null

    if (leftValue === null) return rightValue === null ? 0 : 1
    if (rightValue === null) return -1

    const comparison = collator.compare(leftValue, rightValue)
    return direction === 'ascending' ? comparison : -comparison
}
