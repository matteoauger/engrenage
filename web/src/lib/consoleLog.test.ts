import { describe, expect, it } from 'vitest'

import { ConsoleLogColorizer } from './consoleLog'

const colorizer = () => new ConsoleLogColorizer()

describe('ConsoleLogColorizer', () => {
    it('colors recognized server log levels and preserves their text', () => {
        const output = colorizer().push(
            '14.12.2026 08:00:00 [Server Event] Ready\n',
            'default'
        )

        expect(output).toBe(
            '\u001b[34m14.12.2026 08:00:00 [Server Event] Ready\u001b[39m\n'
        )
    })

    it('colors a prefix split across chunks', () => {
        const formatter = colorizer()

        expect(formatter.push('[Server Notifi', 'colorblind')).toBe('')
        expect(formatter.push('cation] Started\n', 'colorblind')).toBe(
            '[Server Notification] Started\n'
        )
    })

    it('leaves unrecognized output unchanged', () => {
        expect(
            colorizer().push('Dedicated Server now running\n', 'default')
        ).toBe('Dedicated Server now running\n')
    })

    it('colors server messages without a timestamp', () => {
        expect(colorizer().push('[Server Error] Failed\n', 'colorblind')).toBe(
            '\u001b[35m[Server Error] Failed\u001b[39m\n'
        )
    })

    it('flushes a final partial line and resets between sessions', () => {
        const formatter = colorizer()
        expect(
            formatter.push('[Server Warning] still starting', 'default')
        ).toBe('')
        expect(formatter.flush('default')).toBe(
            '\u001b[33m[Server Warning] still starting\u001b[39m'
        )

        formatter.push('[Server Error]', 'default')
        formatter.reset()
        expect(formatter.flush('default')).toBe('')
    })

    it('preserves accented text and CRLF endings', () => {
        expect(
            colorizer().push(
                '[Server Notification] Café, déjà vu\r\n',
                'default'
            )
        ).toBe('[Server Notification] Café, déjà vu\r\n')
    })
})
