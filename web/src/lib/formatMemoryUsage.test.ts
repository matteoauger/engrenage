import { describe, expect, it } from 'vitest'

import { formatMemoryUsage } from './formatMemoryUsage'

describe('formatMemoryUsage', () => {
    it('shows resident memory relative to the available capacity', () => {
        expect(formatMemoryUsage(512 * 1024 ** 2, 2 * 1024 ** 3)).toEqual({
            percent: 25,
            percentLabel: '25.0%',
            used: '512 MiB',
            capacity: '2 GiB',
        })
    })

    it('caps the visual meter while keeping the observed memory amount', () => {
        expect(formatMemoryUsage(2 * 1024 ** 3, 1024 ** 3)).toEqual({
            percent: 100,
            percentLabel: '100.0%',
            used: '2 GiB',
            capacity: '1 GiB',
        })
    })

    it('does not invent a percentage without an effective capacity', () => {
        expect(formatMemoryUsage(512, null)).toBeNull()
        expect(formatMemoryUsage(512, 0)).toBeNull()
        expect(formatMemoryUsage(null, 1024)).toBeNull()
    })
})
