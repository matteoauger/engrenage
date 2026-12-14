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
    const match = LOG_PREFIX.exec(line)
    if (!match) return line

    const level = match[1].toLowerCase() as LogLevel
    const colorCode = LEVEL_CODES[palette][level]
    if (colorCode === null) return line
    const lineEnding = line.match(/\r?\n$/)?.[0] ?? ''
    const content = line.slice(0, line.length - lineEnding.length)

    return `\u001b[${colorCode}m${content}\u001b[39m${lineEnding}`
}
