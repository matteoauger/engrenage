import type { PlayerInfo } from '../api/types'
import {
    getArgumentChoices,
    hasArgumentCompletions,
} from './consoleArgumentCompletions'
import {
    CONSOLE_COMMANDS,
    type ConsoleCommandDefinition,
} from './consoleCommandCatalog'

export { CONSOLE_COMMANDS }

export interface ConsoleSuggestion {
    id: string
    /** Text to insert in place of the active token. */
    value: string
    label: string
    detail: string
    description?: string
    replaceStart: number
    replaceEnd: number
    appendSpace: boolean
}

export interface AppliedConsoleSuggestion {
    value: string
    caret: number
}

export function getConsoleCommandInfo(
    input: string
): ConsoleCommandDefinition | undefined {
    if (!input.startsWith('/')) return undefined
    const rootToken = tokenize(input)[0]?.value
    const name = rootToken?.replace(/^\/+/, '').toLowerCase()
    return CONSOLE_COMMANDS.find((command) => command.name === name)
}

interface Token {
    value: string
    start: number
    end: number
}

interface ActiveToken {
    index: number
    query: string
    replaceStart: number
    replaceEnd: number
}

function tokenize(value: string): Token[] {
    const tokens: Token[] = []
    let tokenStart = -1
    let quote: string | null = null

    for (let index = 0; index < value.length; index += 1) {
        const char = value[index]
        if (tokenStart === -1) {
            if (/\s/.test(char)) continue
            tokenStart = index
        }

        if (quote !== null) {
            if (char === quote) quote = null
        } else if (char === '"' || char === "'") {
            quote = char
        } else if (/\s/.test(char)) {
            tokens.push({
                value: value.slice(tokenStart, index),
                start: tokenStart,
                end: index,
            })
            tokenStart = -1
        }
    }

    if (tokenStart !== -1) {
        tokens.push({
            value: value.slice(tokenStart),
            start: tokenStart,
            end: value.length,
        })
    }
    return tokens
}

function getActiveToken(
    value: string,
    cursor: number,
    tokens: Token[]
): ActiveToken {
    const activeIndex = tokens.findIndex(
        (token) => cursor >= token.start && cursor <= token.end
    )
    if (activeIndex >= 0) {
        const active = tokens[activeIndex]
        return {
            index: activeIndex,
            query: value.slice(active.start, cursor),
            replaceStart: active.start,
            replaceEnd: active.end,
        }
    }

    const precedingTokens = tokens.filter((token) => token.end < cursor)
    return {
        index: precedingTokens.length,
        query: '',
        replaceStart: cursor,
        replaceEnd: cursor,
    }
}

function unquote(value: string): string {
    return value.replace(/^["']|["']$/g, '')
}

function shouldAppendSpace(
    value: string,
    replaceEnd: number,
    appendSpace: boolean
): boolean {
    return (
        appendSpace &&
        (replaceEnd === value.length || !/\s/.test(value[replaceEnd] ?? ''))
    )
}

export function getConsoleSuggestions(
    value: string,
    cursor: number,
    players: PlayerInfo[] = []
): ConsoleSuggestion[] {
    const tokens = tokenize(value)
    const active = getActiveToken(
        value,
        Math.max(0, Math.min(cursor, value.length)),
        tokens
    )
    const query = unquote(active.query).toLowerCase()

    if (active.index === 0) {
        if (!value.startsWith('/')) return []
        const commandQuery = query.replace(/^\/+/, '')
        return CONSOLE_COMMANDS.filter((command) =>
            command.name.startsWith(commandQuery)
        ).map((command) => {
            const hasArguments =
                command.syntax !== '/' + command.name ||
                hasArgumentCompletions(command.name)
            return {
                id: 'command-' + command.name,
                value: '/' + command.name,
                label: '/' + command.name,
                detail: command.syntax.slice(command.name.length + 1).trim(),
                description: command.description,
                replaceStart: active.replaceStart,
                replaceEnd: active.replaceEnd,
                appendSpace: shouldAppendSpace(
                    value,
                    active.replaceEnd,
                    hasArguments
                ),
            }
        })
    }

    const commandName = tokens[0]?.value.replace(/^\/+/, '').toLowerCase()
    if (!commandName) return []

    const argsBefore = tokens
        .slice(1, active.index)
        .map((token) => unquote(token.value).toLowerCase())

    return getArgumentChoices(commandName, argsBefore, players)
        .filter((choice) => choice.value.toLowerCase().startsWith(query))
        .map((choice) => {
            const insertValue = /\s/.test(choice.value)
                ? '"' + choice.value + '"'
                : choice.value
            return {
                id:
                    'argument-' +
                    choice.detail +
                    '-' +
                    choice.value.toLowerCase(),
                value: insertValue,
                label: choice.label,
                detail: choice.detail,
                description: choice.description,
                replaceStart: active.replaceStart,
                replaceEnd: active.replaceEnd,
                appendSpace: shouldAppendSpace(value, active.replaceEnd, true),
            }
        })
}

export function applyConsoleSuggestion(
    input: string,
    suggestion: ConsoleSuggestion
): AppliedConsoleSuggestion {
    const before = input.slice(0, suggestion.replaceStart)
    const after = input.slice(suggestion.replaceEnd)
    const appendSpace = suggestion.appendSpace && !/^\s/.test(after)
    const insertion = suggestion.value + (appendSpace ? ' ' : '')
    return {
        value: before + insertion + after,
        caret: before.length + insertion.length,
    }
}
