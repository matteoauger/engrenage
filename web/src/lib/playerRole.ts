export const PLAYER_ROLE_CODES = [
    'uvisitor',
    'crvisitor',
    'limitedsuplayer',
    'limitedcrplayer',
    'suplayer',
    'crplayer',
    'sumod',
    'crmod',
    'admin',
] as const

export type PlayerRoleCode = (typeof PLAYER_ROLE_CODES)[number]

export const PLAYER_ROLE_PRIVILEGE_LEVELS: Record<PlayerRoleCode, number> = {
    uvisitor: -1,
    crvisitor: -1,
    limitedsuplayer: -1,
    limitedcrplayer: -1,
    suplayer: 0,
    crplayer: 100,
    sumod: 200,
    crmod: 500,
    admin: 99999,
}

export function isPlayerRoleCode(roleCode: string): roleCode is PlayerRoleCode {
    return PLAYER_ROLE_CODES.some(
        (candidate) => candidate === roleCode.toLowerCase()
    )
}
