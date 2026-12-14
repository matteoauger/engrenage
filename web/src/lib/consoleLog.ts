export type ConsoleLogPalette = 'default' | 'colorblind'

type LogLevel = 'notification' | 'event' | 'debug' | 'warning' | 'error'

const LEVEL_CODES: Record<
    ConsoleLogPalette,
    Record<LogLevel, string | null>
> = {
    default: {
        notification: null,
        event: '34',
        debug: '36',
        warning: '33',
        error: '31',
    },
    colorblind: {
        notification: null,
        event: '34',
        debug: '36',
        warning: '33',
        error: '35',
    },
}

const LOG_PREFIX =
    /^(?:\d{2}\.\d{2}\.\d{4} \d{2}:\d{2}:\d{2} )?\[Server (Notification|Event|Debug|Warning|Error)\]/
const MAX_PENDING_CHARS = 64 * 1024

/**
 * Colors complete Vintage Story log lines without changing their text.
 * Incomplete lines are held between calls so a prefix split across WebSocket
 * chunks is classified consistently.
 */
export class ConsoleLogColorizer {
    private pending = ''

    push(chunk: string, palette: ConsoleLogPalette): string {
        this.pending += chunk

        const lastNewline = this.pending.lastIndexOf('\n')
        if (lastNewline === -1) {
            if (this.pending.length <= MAX_PENDING_CHARS) return ''

            const overflow = this.pending
            this.pending = ''
            return overflow
        }

        const complete = this.pending.slice(0, lastNewline + 1)
        this.pending = this.pending.slice(lastNewline + 1)

        if (this.pending.length > MAX_PENDING_CHARS) {
            const overflow = this.pending
            this.pending = ''
            return colorizeLines(complete, palette) + overflow
        }

        return colorizeLines(complete, palette)
    }

    /** Emit a final partial line, e.g. when a history replay terminates. */
    flush(palette: ConsoleLogPalette): string {
        const pending = this.pending
        this.pending = ''
        return colorizeLines(pending, palette)
    }

    /** Discard a partial line when a fresh console session replaces it. */
    reset(): void {
        this.pending = ''
    }
}

function colorizeLines(text: string, palette: ConsoleLogPalette): string {
    return text.replace(/[^\n]*\n|[^\n]+$/g, (line) =>
        colorizeLine(line, palette)
    )
}

function colorizeLine(line: string, palette: ConsoleLogPalette): string {
    const lineEnding = line.match(/\r?\n$/)?.[0] ?? ''
    const content = interpretHtml(
        line.slice(0, line.length - lineEnding.length)
    )
    const match = LOG_PREFIX.exec(content)
    if (!match) return content + lineEnding

    const level = match[1].toLowerCase() as LogLevel
    const colorCode = LEVEL_CODES[palette][level]
    if (colorCode === null) return content + lineEnding

    return `\u001b[${colorCode}m${content}\u001b[39m${lineEnding}`
}

const HTML_ENTITIES: Record<string, string> = {
    amp: '&',
    apos: "'",
    gt: '>',
    lt: '<',
    nbsp: '\u00a0',
    quot: '"',
}

const HTML_TAG = /<!--[\s\S]*?-->|<\/?([a-z][\w:-]*)\b[^>]*>/gi
const HTML_ENTITY = /&(#(?:x[\da-f]+|\d+)|[a-z][\da-z]+);/gi
const HTML_TAG_NAMES = new Set([
    'a',
    'b',
    'blockquote',
    'br',
    'caption',
    'code',
    'dd',
    'div',
    'dl',
    'dt',
    'em',
    'h1',
    'h2',
    'h3',
    'h4',
    'h5',
    'h6',
    'hr',
    'i',
    'li',
    'ol',
    'p',
    'pre',
    's',
    'small',
    'span',
    'strong',
    'sub',
    'sup',
    'u',
    'ul',
])
const TAG_STYLES: Record<string, { open: string; close: string }> = {
    b: { open: '\u001b[1m', close: '\u001b[22m' },
    strong: { open: '\u001b[1m', close: '\u001b[22m' },
    em: { open: '\u001b[3m', close: '\u001b[23m' },
    i: { open: '\u001b[3m', close: '\u001b[23m' },
    s: { open: '\u001b[9m', close: '\u001b[29m' },
    u: { open: '\u001b[4m', close: '\u001b[24m' },
}

/**
 * Convert server-generated HTML fragments to terminal text. Tags are never
 * inserted into the page DOM: supported emphasis becomes ANSI formatting,
 * breaks become newlines, and elements such as <code> and <a> contribute only
 * their text. The console itself already supplies code's monospace styling.
 */
function interpretHtml(text: string): string {
    if (!text.includes('<') && !text.includes('&')) return text

    const styles: string[] = []
    let result = ''
    let cursor = 0

    for (const match of text.matchAll(HTML_TAG)) {
        const index = match.index
        const wholeTag = match[0]
        result += decodeHtmlEntities(text.slice(cursor, index))
        cursor = index + wholeTag.length

        const tag = match[1]?.toLowerCase()
        if (tag === undefined) continue

        if (!HTML_TAG_NAMES.has(tag)) {
            result += wholeTag
            continue
        }

        if (tag === 'br') {
            result += '\n'
        } else if (tag === 'p' || tag === 'div' || tag === 'li') {
            if (
                !wholeTag.startsWith('</') &&
                result !== '' &&
                !result.endsWith('\n')
            ) {
                result += '\n'
            }
        } else {
            const style = TAG_STYLES[tag]
            if (style === undefined || tag === 'code' || tag === 'a') continue

            if (wholeTag.startsWith('</')) {
                const styleIndex = styles.lastIndexOf(tag)
                if (styleIndex === -1) continue
                styles.splice(styleIndex, 1)
                result += style.close
                for (const activeTag of styles) {
                    result += TAG_STYLES[activeTag].open
                }
            } else if (!wholeTag.endsWith('/>')) {
                styles.push(tag)
                result += style.open
            }
        }
    }

    result += decodeHtmlEntities(text.slice(cursor))
    for (const activeTag of styles.reverse()) {
        result += TAG_STYLES[activeTag].close
    }
    return result
}

function decodeHtmlEntities(text: string): string {
    return text.replace(HTML_ENTITY, (entity, value: string) => {
        if (value.startsWith('#')) {
            const isHex = value[1]?.toLowerCase() === 'x'
            const codePoint = Number.parseInt(
                value.slice(isHex ? 2 : 1),
                isHex ? 16 : 10
            )
            if (
                Number.isInteger(codePoint) &&
                codePoint > 0 &&
                codePoint <= 0x10ffff &&
                !(codePoint >= 0xd800 && codePoint <= 0xdfff)
            ) {
                return String.fromCodePoint(codePoint)
            }
            return entity
        }

        return HTML_ENTITIES[value.toLowerCase()] ?? entity
    })
}
