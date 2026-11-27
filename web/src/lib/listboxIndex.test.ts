import { describe, expect, it } from 'vitest'

import { safeActiveIndex } from './listboxIndex'

describe('safeActiveIndex', () => {
    it('clamps an active option when the options shrink', () => {
        expect(safeActiveIndex(5, 3)).toBe(2)
    })

    it('keeps valid indices unchanged', () => {
        expect(safeActiveIndex(1, 3)).toBe(1)
    })

    it('returns -1 when there are no options', () => {
        expect(safeActiveIndex(0, 0)).toBe(-1)
    })
})
