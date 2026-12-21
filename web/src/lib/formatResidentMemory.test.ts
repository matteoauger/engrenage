import { describe, expect, it } from 'vitest'

import { formatResidentMemory } from './formatResidentMemory'

describe('formatResidentMemory', () => {
    it('formats process memory in mebibytes', () => {
        expect(formatResidentMemory(1024 * 1024)).toBe('1 MiB')
        expect(formatResidentMemory(2 * 1024 ** 3)).toBe('2 GiB')
    })

    it('uses an em dash for missing or invalid values', () => {
        expect(formatResidentMemory(null)).toBe('—')
        expect(formatResidentMemory(-1)).toBe('—')
    })
})
