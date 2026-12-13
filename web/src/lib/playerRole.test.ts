import { describe, expect, it } from 'vitest'

import {
    isPlayerRoleCode,
    PLAYER_ROLE_CODES,
    PLAYER_ROLE_PRIVILEGE_LEVELS,
} from './playerRole'

describe('player roles', () => {
    it('exposes all supported server role codes', () => {
        expect(PLAYER_ROLE_CODES).toEqual([
            'uvisitor',
            'crvisitor',
            'limitedsuplayer',
            'limitedcrplayer',
            'suplayer',
            'crplayer',
            'sumod',
            'crmod',
            'admin',
        ])
        expect(isPlayerRoleCode('crmod')).toBe(true)
        expect(isPlayerRoleCode('ADMIN')).toBe(true)
        expect(isPlayerRoleCode('custom')).toBe(false)
    })

    it('exposes each role privilege level', () => {
        expect(PLAYER_ROLE_PRIVILEGE_LEVELS).toEqual({
            uvisitor: -1,
            crvisitor: -1,
            limitedsuplayer: -1,
            limitedcrplayer: -1,
            suplayer: 0,
            crplayer: 100,
            sumod: 200,
            crmod: 500,
            admin: 99999,
        })
    })
})
