import { describe, expect, it } from 'vitest'

import { ConsoleLogColorizer } from './consoleLog'

const colorizer = () => new ConsoleLogColorizer()

describe('ConsoleLogColorizer', () => {
    it.each(['7.3.2025', '07.3.2025', '7.03.2025', '07.03.2025'])(
        'colors variable-width date %s across chunks',
        (date) => {
            const formatter = colorizer()
            expect(formatter.push(`${date} 19:53:34 [Server `)).toBe('')
            expect(formatter.push('Event] Ready\n')).toBe(
                `\u001b[34m${date} 19:53:34 [Server Event] Ready\u001b[39m\n`
            )
        }
    )

    it('colors recognized server log levels and preserves their text', () => {
        const output = colorizer().push(
            '14.12.2026 08:00:00 [Server Event] Ready\n'
        )

        expect(output).toBe(
            '\u001b[34m14.12.2026 08:00:00 [Server Event] Ready\u001b[39m\n'
        )
    })

    it('colors a prefix split across chunks', () => {
        const formatter = colorizer()

        expect(formatter.push('[Server Notifi')).toBe('')
        expect(formatter.push('cation] Started\n')).toBe(
            '[Server Notification] Started\n'
        )
    })

    it('leaves unrecognized output unchanged', () => {
        expect(colorizer().push('Dedicated Server now running\n')).toBe(
            'Dedicated Server now running\n'
        )
    })

    it('colors server messages without a timestamp', () => {
        expect(colorizer().push('[Server Error] Failed\n')).toBe(
            '\u001b[31m[Server Error] Failed\u001b[39m\n'
        )
    })

    it('flushes a final partial line and resets between sessions', () => {
        const formatter = colorizer()
        expect(formatter.push('[Server Warning] still starting')).toBe('')
        expect(formatter.flush()).toBe(
            '\u001b[33m[Server Warning] still starting\u001b[39m'
        )

        formatter.push('[Server Error]')
        formatter.reset()
        expect(formatter.flush()).toBe('')
    })

    it('preserves accented text and CRLF endings', () => {
        expect(
            colorizer().push('[Server Notification] Café, déjà vu\r\n')
        ).toBe('[Server Notification] Café, déjà vu\r\n')
    })

    it('interprets server HTML while keeping code in console formatting', () => {
        expect(
            colorizer().push(
                '[Server Notification] <code>/setblock <i>&lt;block code&gt;</i></code> : Set a block<br> More info: <a href="chattype:///help">/help</a>\n'
            )
        ).toBe(
            '[Server Notification] /setblock \u001b[3m<block code>\u001b[23m : Set a block\n More info: /help\n'
        )
    })

    it('decodes numeric and named entities in HTML fragments', () => {
        expect(
            colorizer().push(
                '[Server Notification] &quot;A&nbsp;&amp;&#x42;&#67;&apos;\n'
            )
        ).toBe('[Server Notification] "A\u00a0&BC\'\n')
    })

    it('leaves plain console text unchanged', () => {
        expect(
            colorizer().push(
                '[Server Notification] Use <position> to target a block\n'
            )
        ).toBe('[Server Notification] Use <position> to target a block\n')
    })
})
