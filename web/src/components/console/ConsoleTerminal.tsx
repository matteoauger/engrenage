import '@xterm/xterm/css/xterm.css'
import '../../assets/fonts/console.css'

import { FitAddon } from '@xterm/addon-fit'
import { Terminal } from '@xterm/xterm'
import type { ITheme } from '@xterm/xterm'
import { useEffect, useImperativeHandle, useRef, type Ref } from 'react'

import type { ConsoleLogPalette } from '../../api/types'
import { ConsoleLogColorizer } from '../../lib/consoleLog'

/**
 * The xterm wrapper: owns the terminal instance (mount/dispose lifecycle,
 * FitAddon + ResizeObserver refit) and the local line editor.
 *
 * Line editing lives here, not on the server: the child's stdin is a pipe
 * (no TTY line discipline — no echo, no backspace handling server-side),
 * so the editor buffers keystrokes locally, echoes them into the
 * terminal, and forwards each completed line to the server as one chunk
 * with its trailing newline (`onLine`).
 */

export interface ConsoleTerminalHandle {
    /** Append one chunk of server output, coloring recognized log levels. */
    write(data: string): void
    /** Clear the whole scrollback (used when a fresh session's history
     *  replay is about to arrive). */
    reset(): void
    /** Flush a final partial log line at the end of a history replay. */
    flushOutput(): void
}

export function ConsoleTerminal({
    onLine,
    palette = 'default',
    ref,
}: {
    /** A completed input line, still without its newline (the caller
     *  owns the framing: `send(line + '\n')`). */
    onLine: (line: string) => void
    palette?: ConsoleLogPalette
    ref?: Ref<ConsoleTerminalHandle>
}) {
    const containerRef = useRef<HTMLDivElement>(null)
    const termRef = useRef<Terminal | null>(null)
    // Input line echo/editing buffer (code points, popped one at a time).
    const lineBufferRef = useRef<string[]>([])
    // Server output that arrived before the deferred terminal setup ran;
    // flushed in order on open. The console WS can deliver the session
    // announcement plus history within the mount's first task, beating
    // the setup timer — without this buffer those frames would be lost.
    const pendingRef = useRef<
        Array<{ kind: 'write'; data: string } | { kind: 'flush' }>
    >([])
    const colorizerRef = useRef<ConsoleLogColorizer | null>(null)
    const paletteRef = useRef(palette)
    const onLineRef = useRef(onLine)
    // Sync after render (the react-compiler refs rule forbids writing
    // refs during render).
    useEffect(() => {
        onLineRef.current = onLine
    })
    useEffect(() => {
        paletteRef.current = palette
        if (termRef.current !== null) {
            termRef.current.options.theme = buildTheme(palette)
        }
    }, [palette])

    function writeFormatted(term: Terminal, data: string) {
        const colorizer = colorizerRef.current
        if (colorizer === null) {
            term.write(data)
            return
        }
        const output = colorizer.push(data, paletteRef.current)
        if (output !== '') term.write(output)
    }

    function flushFormatted(term: Terminal) {
        const colorizer = colorizerRef.current
        if (colorizer === null) return
        const output = colorizer.flush(paletteRef.current)
        if (output !== '') term.write(output)
    }

    useImperativeHandle(
        ref,
        () => ({
            write(data: string) {
                if (termRef.current !== null) {
                    writeFormatted(termRef.current, data)
                } else {
                    pendingRef.current.push({ kind: 'write', data })
                }
            },
            flushOutput() {
                if (termRef.current !== null) {
                    flushFormatted(termRef.current)
                } else {
                    pendingRef.current.push({ kind: 'flush' })
                }
            },
            reset() {
                // A clear also invalidates anything buffered: the reset
                // announces a fresh session whose history follows.
                pendingRef.current = []
                colorizerRef.current?.reset()
                if (termRef.current !== null) termRef.current.reset()
            },
        }),
        []
    )

    useEffect(() => {
        const maybeContainer = containerRef.current
        if (maybeContainer === null) return
        const container: HTMLDivElement = maybeContainer

        // Terminal creation is deferred by one task and cancelled by the
        // cleanup: under React StrictMode the simulated
        // unmount/remount disposes the first terminal before its
        // internal Viewport setup timer (scheduled inside `open`) runs,
        // and that zombie timer then crashes on the disposed render
        // service (`this._renderer.value is undefined`). Deferring keeps
        // the StrictMode first pass from ever creating a terminal, while
        // the second pass creates exactly one.
        let cancelled = false
        let teardown: (() => void) | null = null

        async function setup() {
            if (cancelled) return

            try {
                await Promise.all([
                    document.fonts.load('14px "Engrenage Console"'),
                    document.fonts.load('bold 14px "Engrenage Console"'),
                ])
            } catch {
                // xterm retains the platform monospace fallback if the
                // bundled face cannot be loaded.
            }
            if (cancelled) return

            const term = new Terminal({
                cursorBlink: true,
                fontFamily:
                    '"Engrenage Console", ui-monospace, "SFMono-Regular", Menlo, Monaco, Consolas, monospace',
                // Server output is LF-only (the bridge forwards the
                // child's output verbatim); xterm's line feed only
                // resets the column when this is on — otherwise every
                // line stair-steps from where the previous one ended.
                convertEol: true,
                scrollback: 5000,
                fontSize: window.matchMedia('(min-width: 640px)').matches
                    ? 14
                    : 12,
                theme: buildTheme(paletteRef.current),
            })
            termRef.current = term
            colorizerRef.current = new ConsoleLogColorizer()
            const fit = new FitAddon()
            term.loadAddon(fit)
            term.open(container)
            term.focus()

            // Frames buffered while the setup timer pended.
            for (const operation of pendingRef.current) {
                if (operation.kind === 'write') {
                    writeFormatted(term, operation.data)
                } else {
                    flushFormatted(term)
                }
            }
            pendingRef.current = []

            function refit() {
                try {
                    fit.fit()
                } catch {
                    // Fitting before the container has a usable size
                    // throws; a later resize recovers.
                }
            }

            function handleKey(data: string) {
                for (const char of Array.from(data)) {
                    if (char === '\r') {
                        // Enter: submit the buffered line with its
                        // framing newline and start a fresh one.
                        term.write('\r\n')
                        onLineRef.current(lineBufferRef.current.join(''))
                        lineBufferRef.current = []
                    } else if (char === '\x7f' || char === '\x08') {
                        // Backspace (DEL, and BS for Ctrl+H-style
                        // input): erase locally (the pipe cannot).
                        if (lineBufferRef.current.length > 0) {
                            lineBufferRef.current.pop()
                            term.write('\b \b')
                        }
                    } else if (char === '\x15') {
                        // Ctrl+U: clear the current line.
                        lineBufferRef.current = []
                        term.write('\r\x1b[2K')
                    } else if (char >= ' ') {
                        lineBufferRef.current.push(char)
                        term.write(char)
                    }
                    // Other control characters (Tab, Ctrl+C, …) are
                    // ignored: there is no server-side job control over
                    // a pipe.
                }
            }

            // Local line editor: every keystroke is interpreted here.
            term.onData(handleKey)

            // Keep the font size responsive across the `sm` breakpoint.
            const sizeQuery = window.matchMedia('(min-width: 640px)')
            const onSizeChange = (event: MediaQueryListEvent) => {
                term.options.fontSize = event.matches ? 14 : 12
                refit()
            }
            sizeQuery.addEventListener('change', onSizeChange)

            const observer = new ResizeObserver(() => {
                refit()
            })
            observer.observe(container)

            // Keep the theme in sync when the `.dark` class flips on
            // <html> (prefers-color-scheme today, manual toggle later).
            const themeWatcher = new MutationObserver(() => {
                term.options.theme = buildTheme(paletteRef.current)
            })
            themeWatcher.observe(document.documentElement, {
                attributeFilter: ['class'],
            })

            // Initial fit once the container has laid out.
            refit()

            teardown = () => {
                themeWatcher.disconnect()
                observer.disconnect()
                sizeQuery.removeEventListener('change', onSizeChange)
            }
        }

        const timer = setTimeout(() => {
            void setup()
        })

        return () => {
            cancelled = true
            clearTimeout(timer)
            teardown?.()
            termRef.current?.dispose()
            termRef.current = null
            colorizerRef.current = null
            lineBufferRef.current = []
            pendingRef.current = []
        }
    }, [])

    return <div ref={containerRef} className="h-full min-h-0 w-full" />
}

/** Build the terminal palette from app tokens and the global log palette. */
function buildTheme(palette: ConsoleLogPalette): ITheme {
    const tokens = readTokens()
    const colorblindColors = document.documentElement.classList.contains('dark')
        ? {
              event: '#64b5f6',
              debug: '#4db6ac',
              warning: '#ffd54f',
              error: '#f06292',
          }
        : {
              event: '#1565c0',
              debug: '#00695c',
              warning: '#8a6500',
              error: '#c2185b',
          }
    const logColors =
        palette === 'colorblind'
            ? colorblindColors
            : {
                  event: tokens.info,
                  debug: tokens.muted,
                  warning: tokens.warning,
                  error: tokens.danger,
              }
    return {
        background: tokens.bg,
        foreground: tokens.text,
        cursor: tokens.accent,
        cursorAccent: tokens.bg,
        selectionBackground: tokens.accentHover,
        black: tokens.border,
        red: logColors.error,
        green: tokens.success,
        yellow: logColors.warning,
        blue: logColors.event,
        magenta: palette === 'colorblind' ? logColors.error : tokens.accent,
        cyan: logColors.debug,
        white: tokens.text,
    }
}

/** Read the current design tokens off <html> (the @theme variables). */
function readTokens(): Record<string, string> {
    const style = getComputedStyle(document.documentElement)
    const read = (name: string) =>
        style.getPropertyValue(name).trim() || '#000000'
    return {
        bg: read('--bg'),
        surface: read('--surface'),
        border: read('--border'),
        text: read('--text'),
        muted: read('--text-muted'),
        accent: read('--accent'),
        accentHover: read('--accent-hover'),
        success: read('--success'),
        danger: read('--danger'),
        warning: read('--warning'),
        info: read('--info'),
    }
}
