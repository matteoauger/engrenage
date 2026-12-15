import type { PlayerInfo } from '../api/types'
import { CONSOLE_COMMANDS } from './consoleCommandCatalog'
import { PLAYER_ROLE_CODES } from './playerRole'

interface StaticChoice {
    value: string
    description?: string
}

type CompletionSource =
    | { kind: 'static'; label: string; choices: StaticChoice[] }
    | {
          kind: 'players'
          label: string
          onlineOnly?: boolean
          bannedOnly?: boolean
      }
    | { kind: 'roles'; label: string }

interface CompletionRule {
    command: string
    /** Arguments before the active argument; `*` matches any one argument. */
    before: string[]
    source: CompletionSource
}

const choiceSource = (
    label: string,
    values: string[],
    description?: string
): CompletionSource => ({
    kind: 'static',
    label,
    choices: values.map((value) => ({ value, description })),
})

const GAME_MODES = [
    { value: 'guest', description: 'Cannot place or remove blocks.' },
    { value: 'survival', description: 'Standard survival mode.' },
    { value: 'creative', description: 'Creative inventory and flight.' },
    { value: 'spectator', description: 'Fly and observe without interacting.' },
]

const COMPLETION_RULES: CompletionRule[] = [
    {
        command: 'help',
        before: [],
        source: {
            kind: 'static',
            label: 'Command',
            choices: CONSOLE_COMMANDS.map(({ name }) => ({ value: name })),
        },
    },
    ...['gamemode', 'gm'].flatMap((command) => [
        {
            command,
            before: [],
            source: {
                kind: 'static' as const,
                label: 'Game mode',
                choices: GAME_MODES,
            },
        },
        {
            command,
            before: [],
            source: { kind: 'players' as const, label: 'Player' },
        },
        {
            command,
            before: ['*'],
            source: {
                kind: 'static' as const,
                label: 'Game mode',
                choices: GAME_MODES,
            },
        },
    ]),
    ...['ban', 'hardban', 'op', 'player'].map((command) => ({
        command,
        before: [],
        source: { kind: 'players' as const, label: 'Player' },
    })),
    {
        command: 'kick',
        before: [],
        source: {
            kind: 'players',
            label: 'Online player',
            onlineOnly: true,
        },
    },
    {
        command: 'unban',
        before: [],
        source: { kind: 'players', label: 'Banned player', bannedOnly: true },
    },
    {
        command: 'tp',
        before: [],
        source: { kind: 'players', label: 'Player' },
    },
    {
        command: 'tp',
        before: ['*'],
        source: { kind: 'players', label: 'Player' },
    },
    {
        command: 'role',
        before: [],
        source: { kind: 'roles', label: 'Role' },
    },
    {
        command: 'role',
        before: ['*'],
        source: choiceSource('Role property', [
            'spawnpoint',
            'privilege',
            'landclaimallowance',
            'landclaimmaxareas',
            'landclaimminsize',
        ]),
    },
    {
        command: 'role',
        before: ['*', 'privilege'],
        source: choiceSource('Action', ['grant', 'revoke']),
    },
    {
        command: 'player',
        before: ['*'],
        source: choiceSource('Player property', [
            'movespeed',
            'clearinv',
            'wipedata',
            'whitelist',
            'privilege',
            'role',
            'entity',
            'stats',
            'gamemode',
            'landclaimallowance',
            'landclaimmaxareas',
            'allowcharselonce',
        ]),
    },
    {
        command: 'player',
        before: ['*', 'role'],
        source: { kind: 'roles', label: 'Role' },
    },
    {
        command: 'player',
        before: ['*', 'gamemode'],
        source: {
            kind: 'static',
            label: 'Game mode',
            choices: GAME_MODES,
        },
    },
    {
        command: 'player',
        before: ['*', 'privilege'],
        source: choiceSource('Action', ['grant', 'revoke']),
    },
    {
        command: 'list',
        before: [],
        source: choiceSource('List', [
            'clients',
            'banned',
            'roles',
            'privileges',
        ]),
    },
    {
        command: 'tpstoryloc',
        before: [],
        source: choiceSource('Story location', [
            'resonancearchive',
            'lazaret',
            'village',
            'devastationarea',
            'tobiascave',
            'treasurehunter',
        ]),
    },
    {
        command: 'upnp',
        before: [],
        source: choiceSource('State', ['on', 'off']),
    },
    {
        command: 'wcc',
        before: [],
        source: choiceSource('Value type', [
            'bool',
            'double',
            'float',
            'int',
            'string',
        ]),
    },
    {
        command: 'worldconfigcreate',
        before: [],
        source: choiceSource('Value type', [
            'bool',
            'double',
            'float',
            'int',
            'string',
        ]),
    },
    {
        command: 'serverconfig',
        before: ['whitelistmode'],
        source: choiceSource('Whitelist mode', [
            'default',
            'off',
            'on',
            '0',
            '1',
            '2',
        ]),
    },
    {
        command: 'weather',
        before: [],
        // Supplemental values come from the Vintage Story wiki linked in
        // docs/references.md; the wiki warns that its command page is old.
        source: choiceSource('Weather action', [
            'setprecip',
            'setprecipa',
            'stoprain',
            'acp',
            'lp',
            't',
            'c',
            'setw',
            'setev',
            'setevr',
            'set',
            'seti',
            'setirandom',
            'setir',
        ]),
    },
    {
        command: 'weather',
        before: ['setw'],
        source: choiceSource('Wind pattern', [
            'lightbreeze',
            'mediumbreeze',
            'still',
            'storm',
            'strongbreeze',
        ]),
    },
    {
        command: 'time',
        before: [],
        source: choiceSource('Time action', [
            'stop',
            'resume',
            'set',
            'setmonth',
            'add',
            'speed',
            'hoursperday',
            'calendarspeedmul',
        ]),
    },
    {
        command: 'time',
        before: ['set'],
        source: choiceSource('Time preset', [
            'lunch',
            'day',
            'night',
            'latenight',
            'morning',
            'latemorning',
            'sunrise',
            'sunset',
            'afternoon',
            'midnight',
            'witchinghour',
        ]),
    },
    {
        command: 'time',
        before: ['setmonth'],
        source: choiceSource('Month', [
            'jan',
            'feb',
            'mar',
            'apr',
            'may',
            'jun',
            'jul',
            'aug',
            'sep',
            'oct',
            'nov',
            'dec',
        ]),
    },
]

function ruleMatches(rule: CompletionRule, before: string[]): boolean {
    return (
        rule.before.length === before.length &&
        rule.before.every(
            (expected, index) =>
                expected === '*' || expected === before[index]?.toLowerCase()
        )
    )
}

function playerName(player: PlayerInfo): string | null {
    return (
        player.name?.trim() ||
        player.whitelistEntry?.playerName?.trim() ||
        player.banEntry?.playerName?.trim() ||
        null
    )
}

function getSourceChoices(
    source: CompletionSource,
    players: PlayerInfo[]
): StaticChoice[] {
    switch (source.kind) {
        case 'static':
            return source.choices
        case 'players': {
            const choices = players
                .filter((player) => {
                    if (source.onlineOnly && player.onlineStatus !== 'online')
                        return false
                    if (source.bannedOnly && player.banStatus !== 'listed')
                        return false
                    return true
                })
                .flatMap((player) => {
                    const name = playerName(player)
                    return name === null
                        ? []
                        : [
                              {
                                  value: name,
                                  description:
                                      player.onlineStatus === 'online'
                                          ? 'Online player'
                                          : player.onlineStatus === 'offline'
                                            ? 'Offline player'
                                            : undefined,
                              },
                          ]
                })
            const seen = new Set<string>()
            return choices
                .sort((left, right) => left.value.localeCompare(right.value))
                .filter((choice) => {
                    const normalized = choice.value.toLowerCase()
                    if (seen.has(normalized)) return false
                    seen.add(normalized)
                    return true
                })
        }
        case 'roles': {
            const roles = [
                ...PLAYER_ROLE_CODES,
                ...players.flatMap((player) =>
                    player.roleCode === null ? [] : [player.roleCode]
                ),
            ]
            return [...new Set(roles)]
                .sort((left, right) => left.localeCompare(right))
                .map((value) => ({ value }))
        }
    }
}

export interface ArgumentChoice {
    value: string
    label: string
    detail: string
    description?: string
}

export function hasArgumentCompletions(commandName: string): boolean {
    return COMPLETION_RULES.some(
        (rule) => rule.command === commandName && rule.before.length === 0
    )
}

export function getArgumentChoices(
    commandName: string,
    argsBefore: string[],
    players: PlayerInfo[]
): ArgumentChoice[] {
    const rules = COMPLETION_RULES.filter(
        (rule) => rule.command === commandName && ruleMatches(rule, argsBefore)
    )
    const seen = new Set<string>()
    const choices: ArgumentChoice[] = []

    for (const rule of rules) {
        for (const choice of getSourceChoices(rule.source, players)) {
            const normalized = choice.value.toLowerCase()
            if (seen.has(normalized)) continue
            seen.add(normalized)
            choices.push({
                value: choice.value,
                label: choice.value,
                detail: rule.source.label,
                description: choice.description,
            })
        }
    }

    return choices
}
