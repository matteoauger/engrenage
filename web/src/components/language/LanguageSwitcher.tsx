import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { useTranslation } from 'react-i18next'

import { LANGUAGES, setLanguage, type LanguageCode } from '../../i18n'
import { cn } from '../../lib/cn'
import { FLAGS } from './flags'

const LIST_ID = 'language-switcher-list'
const optionId = (code: LanguageCode) => `${LIST_ID}-option-${code}`

export function LanguageSwitcher() {
    const { i18n, t } = useTranslation()
    const [open, setOpen] = useState(false)
    const [activeIndex, setActiveIndex] = useState(0)
    const rootRef = useRef<HTMLDivElement>(null)
    const buttonRef = useRef<HTMLButtonElement>(null)

    const current = (LANGUAGES.find(
        (language) => language.code === i18n.language
    )?.code ?? 'en') as LanguageCode
    const currentMeta = LANGUAGES.find((language) => language.code === current)!

    function close(refocus: boolean) {
        setOpen(false)
        if (refocus) buttonRef.current?.focus()
    }

    function toggle() {
        if (open) {
            close(true)
            return
        }
        setActiveIndex(
            LANGUAGES.findIndex((language) => language.code === current)
        )
        setOpen(true)
    }

    function select(code: LanguageCode) {
        setLanguage(code)
        close(true)
    }

    function onKeyDown(event: KeyboardEvent) {
        if (!open) {
            if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(event.key)) {
                event.preventDefault()
                toggle()
            }
            return
        }
        switch (event.key) {
            case 'Escape':
                event.preventDefault()
                close(true)
                break
            case 'ArrowDown':
                event.preventDefault()
                setActiveIndex((index) =>
                    Math.min(index + 1, LANGUAGES.length - 1)
                )
                break
            case 'ArrowUp':
                event.preventDefault()
                setActiveIndex((index) => Math.max(index - 1, 0))
                break
            case 'Home':
                event.preventDefault()
                setActiveIndex(0)
                break
            case 'End':
                event.preventDefault()
                setActiveIndex(LANGUAGES.length - 1)
                break
            case 'Enter':
            case ' ':
                event.preventDefault()
                select(LANGUAGES[activeIndex].code)
                break
            case 'Tab':
                // Let focus leave naturally, without bouncing it back.
                close(false)
                break
        }
    }

    // Outside clicks dismiss the list.
    useEffect(() => {
        if (!open) return
        function onPointerDown(event: PointerEvent) {
            if (!rootRef.current?.contains(event.target as Node)) close(false)
        }
        document.addEventListener('pointerdown', onPointerDown)
        return () => document.removeEventListener('pointerdown', onPointerDown)
    }, [open])

    return (
        <div ref={rootRef} className="relative">
            <button
                ref={buttonRef}
                type="button"
                onClick={toggle}
                onKeyDown={onKeyDown}
                aria-haspopup="listbox"
                aria-expanded={open}
                aria-controls={open ? LIST_ID : undefined}
                aria-activedescendant={
                    open ? optionId(LANGUAGES[activeIndex].code) : undefined
                }
                aria-label={t('nav.language')}
                className="flex items-center gap-1.5 rounded-md border bg-surface px-2 py-1 text-xs text-text-muted outline-none hover:bg-surface-hover focus:border-accent"
            >
                <img
                    src={FLAGS[current]}
                    alt=""
                    aria-hidden="true"
                    className="h-3 w-4 rounded-[2px] object-cover"
                />
                <span>{currentMeta.label}</span>
                <svg
                    viewBox="0 0 12 12"
                    aria-hidden="true"
                    className="size-2.5 opacity-60"
                >
                    <path
                        d="M2 4l4 4 4-4"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.5"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                    />
                </svg>
            </button>
            {open && (
                <ul
                    id={LIST_ID}
                    role="listbox"
                    aria-label={t('nav.language')}
                    className="absolute right-0 z-20 mt-1 w-40 overflow-hidden rounded-md border bg-surface py-1 shadow-md"
                >
                    {LANGUAGES.map((language, index) => (
                        <li
                            key={language.code}
                            id={optionId(language.code)}
                            role="option"
                            aria-selected={language.code === current}
                            onClick={() => select(language.code)}
                            onMouseMove={() => setActiveIndex(index)}
                            className={cn(
                                'flex cursor-pointer items-center gap-2 px-3 py-1.5 text-xs',
                                index === activeIndex
                                    ? 'bg-surface-hover text-text'
                                    : 'text-text-muted'
                            )}
                        >
                            <img
                                src={FLAGS[language.code]}
                                alt=""
                                aria-hidden="true"
                                className="h-3 w-4 rounded-[2px] object-cover"
                            />
                            <span>{language.label}</span>
                            {language.code === current && (
                                <span
                                    aria-hidden="true"
                                    className="ml-auto text-accent"
                                >
                                    ✓
                                </span>
                            )}
                        </li>
                    ))}
                </ul>
            )}
        </div>
    )
}
