import { describe, expect, it } from 'vitest'

import { parsePort } from './port'

describe('parsePort', () => {
    it('accepts decimal integers in range', () => {
        expect(parsePort('42420')).toBe(42420)
        expect(parsePort('1')).toBe(1)
        expect(parsePort('65535')).toBe(65535)
        expect(parsePort(' 43000 ')).toBe(43000)
    })

    it('rejects out-of-range values', () => {
        expect(parsePort('0')).toBeNull()
        expect(parsePort('65536')).toBeNull()
        expect(parsePort('99999999999')).toBeNull()
    })

    it('rejects non-integers and non-numeric input', () => {
        expect(parsePort('')).toBeNull()
        expect(parsePort('4.5')).toBeNull()
        expect(parsePort('-1')).toBeNull()
        expect(parsePort('0x1f90')).toBeNull()
        expect(parsePort('abc')).toBeNull()
    })
})
