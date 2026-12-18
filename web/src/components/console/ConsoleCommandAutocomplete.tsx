import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { KeyboardEvent } from 'react'
import { useTranslation } from 'react-i18next'

import type { PlayerInfo } from '../../api/types'
import { TextField } from '../ui/form/TextField'
import {
    applyConsoleSuggestion,
    getConsoleCommandInfo,
    getConsoleSuggestions,
} from '../../lib/consoleAutocomplete'

export function ConsoleCommandAutocomplete({
    value,
    players,
    disabled,
    onChange,
    onHistoryNavigate,
}: {
    value: string
    players: PlayerInfo[]
    disabled: boolean
    onChange: (value: string) => void
    onHistoryNavigate: (direction: 'older' | 'newer') => void
}) {
    const { t } = useTranslation()
    const inputRef = useRef<HTMLInputElement>(null)
    const pendingCaretRef = useRef<number | null>(null)
    const [cursor, setCursor] = useState(value.length)
    const [open, setOpen] = useState(false)
    const [activeIndex, setActiveIndex] = useState(0)
    const suggestions = useMemo(
        () => getConsoleSuggestions(value, cursor, players),
        [value, cursor, players]
    )
    const commandInfo = getConsoleCommandInfo(value)
    const selectedIndex =
        suggestions.length === 0
            ? -1
            : Math.min(activeIndex, suggestions.length - 1)
    const isVisible = open && !disabled && suggestions.length > 0

    useLayoutEffect(() => {
        const pendingCaret = pendingCaretRef.current
        if (pendingCaret === null) return
        inputRef.current?.setSelectionRange(pendingCaret, pendingCaret)
        pendingCaretRef.current = null
    }, [value])

    useEffect(() => {
        if (!isVisible || selectedIndex < 0) return
        document
            .getElementById(`console-command-suggestion-${selectedIndex}`)
            ?.scrollIntoView({ block: 'nearest' })
    }, [isVisible, selectedIndex])

    function completeSuggestion(suggestion: (typeof suggestions)[number]) {
        const applied = applyConsoleSuggestion(value, suggestion)
        pendingCaretRef.current = applied.caret
        setCursor(applied.caret)
        setActiveIndex(0)
        onChange(applied.value)
        setOpen(true)
    }

    function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
        if (!isVisible) {
            if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
                event.preventDefault()
                onHistoryNavigate(event.key === 'ArrowUp' ? 'older' : 'newer')
            } else if (event.key === 'Escape') {
                setOpen(false)
            }
            return
        }

        switch (event.key) {
            case 'ArrowDown':
                event.preventDefault()
                setActiveIndex((index) => (index + 1) % suggestions.length)
                break
            case 'ArrowUp':
                event.preventDefault()
                setActiveIndex(
                    (index) =>
                        (index - 1 + suggestions.length) % suggestions.length
                )
                break
            case 'Tab':
                event.preventDefault()
                if (selectedIndex >= 0) {
                    completeSuggestion(suggestions[selectedIndex])
                }
                break
            case 'Escape':
                event.preventDefault()
                setOpen(false)
                break
        }
    }

    return (
        <div className="relative min-w-0 flex-1">
            <TextField
                ref={inputRef}
                aria-label={t('console.commandLabel')}
                aria-autocomplete="list"
                aria-expanded={isVisible}
                aria-haspopup="listbox"
                aria-controls={
                    isVisible ? 'console-command-suggestions' : undefined
                }
                aria-activedescendant={
                    isVisible && selectedIndex >= 0
                        ? `console-command-suggestion-${selectedIndex}`
                        : undefined
                }
                autoComplete="off"
                className="w-full"
                disabled={disabled}
                onBlur={() => setOpen(false)}
                onChange={(event) => {
                    setCursor(event.target.selectionStart ?? value.length)
                    setActiveIndex(0)
                    onChange(event.target.value)
                    setOpen(event.target.value.startsWith('/'))
                }}
                onFocus={(event) => {
                    setCursor(
                        event.currentTarget.selectionStart ?? value.length
                    )
                    setOpen(value.startsWith('/'))
                }}
                onKeyDown={handleKeyDown}
                onSelect={(event) =>
                    setCursor(
                        event.currentTarget.selectionStart ?? value.length
                    )
                }
                placeholder={t('console.commandPlaceholder')}
                role="combobox"
                value={value}
            />
            {isVisible && (
                <div className="absolute bottom-full z-30 mb-1 w-full overflow-hidden rounded-md border bg-surface shadow-lg">
                    {commandInfo && (
                        <div className="border-b px-3 py-2">
                            <code className="block truncate font-mono text-xs text-text">
                                {commandInfo.syntax}
                            </code>
                            <p className="mt-1 text-xs text-text-muted">
                                {commandInfo.description}
                            </p>
                        </div>
                    )}
                    <ul
                        id="console-command-suggestions"
                        role="listbox"
                        aria-label={t('console.autocomplete.suggestions')}
                        className="max-h-64 overflow-y-auto"
                    >
                        {suggestions.map((suggestion, index) => (
                            <li
                                id={`console-command-suggestion-${index}`}
                                key={suggestion.id}
                                role="option"
                                aria-label={[
                                    suggestion.label,
                                    suggestion.detail,
                                    suggestion.description,
                                ]
                                    .filter(Boolean)
                                    .join(', ')}
                                aria-selected={index === selectedIndex}
                                onMouseDown={(event) => event.preventDefault()}
                                onMouseMove={() => setActiveIndex(index)}
                                onClick={() => completeSuggestion(suggestion)}
                                className={
                                    index === selectedIndex
                                        ? 'cursor-pointer bg-surface-hover px-3 py-2 text-text'
                                        : 'cursor-pointer px-3 py-2 text-text-muted hover:bg-surface-hover hover:text-text'
                                }
                            >
                                <span className="block truncate text-sm font-medium">
                                    {suggestion.label}
                                    <span className="ml-2 text-xs font-normal text-text-muted">
                                        {suggestion.detail}
                                    </span>
                                </span>
                                {suggestion.description && (
                                    <span className="mt-0.5 block truncate text-xs text-text-muted">
                                        {suggestion.description}
                                    </span>
                                )}
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </div>
    )
}
