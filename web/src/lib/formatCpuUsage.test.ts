import { describe, expect, it } from 'vitest'
import { formatCpuUsage } from './formatCpuUsage'

describe('formatCpuUsage', () => {
    it('shows the process share of allowed CPU and its core equivalent', () => {
        expect(formatCpuUsage(111.1, 32)).toEqual({
            percent: '3.5%',
            usedCores: '1.11',
            capacityCores: '32.00',
        })
    })

    it('respects fractional CPU quotas and caps short-term spikes', () => {
        expect(formatCpuUsage(75, 1.5)?.percent).toBe('50.0%')
        expect(formatCpuUsage(111.1, 1)?.percent).toBe('100.0%')
    })

    it('does not present a misleading percentage when capacity is unknown', () => {
        expect(formatCpuUsage(111.1, null)).toBeNull()
        expect(formatCpuUsage(null, 4)).toBeNull()
        expect(formatCpuUsage(111.1, 0)).toBeNull()
    })
})
