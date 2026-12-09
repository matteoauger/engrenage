import { describe, expect, it } from 'vitest'

import {
    compareLastJoined,
    compareNullableText,
    parseServerDate,
} from './playerSort'

const collator = new Intl.Collator('en', {
    sensitivity: 'base',
    numeric: true,
})

describe('parseServerDate', () => {
    it('parses month-first server dates with an AM/PM time', () => {
        expect(parseServerDate('11/30/2026 8:43 PM')).toBe(
            Date.UTC(2026, 10, 30, 20, 43)
        )
    })

    it('parses day-first dotted server dates with a 24-hour time', () => {
        expect(parseServerDate('8.12.2026 18:58:34')).toBe(
            Date.UTC(2026, 11, 8, 18, 58, 34)
        )
    })

    it('parses ISO timestamps', () => {
        expect(parseServerDate('2026-12-08T18:58:34Z')).toBe(
            Date.parse('2026-12-08T18:58:34Z')
        )
    })

    it('returns null for invalid server dates', () => {
        expect(parseServerDate('31/31/2026 18:58')).toBe(null)
    })
})

describe('last-joined sorting', () => {
    it('orders dates chronologically across month and year boundaries', () => {
        expect(
            compareLastJoined(
                '12/31/2026 11:00 PM',
                '1/2/2027 1:00 AM',
                collator,
                'ascending'
            )
        ).toBeLessThan(0)
    })

    it('orders the time of day chronologically', () => {
        expect(
            compareLastJoined(
                '1/2/2027 11:00 AM',
                '1/2/2027 1:00 PM',
                collator,
                'ascending'
            )
        ).toBeLessThan(0)
    })

    it('keeps missing values last in either direction', () => {
        expect(
            compareLastJoined(null, '1/2/2027 1:00 AM', collator, 'ascending')
        ).toBeGreaterThan(0)
        expect(
            compareLastJoined(null, '1/2/2027 1:00 AM', collator, 'descending')
        ).toBeGreaterThan(0)
    })

    it('falls back to text ordering when both dates are unrecognized', () => {
        expect(
            compareLastJoined('date B', 'date A', collator, 'ascending')
        ).toBeGreaterThan(0)
    })
})

describe('nullable text sorting', () => {
    it('keeps unknown roles last in either direction', () => {
        expect(
            compareNullableText(null, 'admin', collator, 'ascending')
        ).toBeGreaterThan(0)
        expect(
            compareNullableText(null, 'admin', collator, 'descending')
        ).toBeGreaterThan(0)
    })
})
