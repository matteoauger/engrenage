import {
    useEffect,
    useRef,
    useState,
    type KeyboardEvent,
    type ReactNode,
} from 'react'

import { cn } from '../../lib/cn'
import { safeActiveIndex } from '../../lib/listboxIndex'

/**
 * Generic single-select ARIA listbox: native `<option>` elements cannot
 * carry markup (chips, flags), so anything richer than plain text renders
 * through this component instead.
 *
 * The listbox pattern keeps focus on the trigger button while open
 * (`aria-activedescendant` tracks the highlighted option). Arrow keys /
 * Home / End navigate, Enter / Space select, Escape closes and refocuses,
 * Tab and outside clicks dismiss.
 */
export function SelectListbox<T extends string>({
    id,
    ariaLabel,
    value,
    options,
    onChange,
    triggerClassName,
    listClassName,
    rowClassName,
}: {
    id: string
    /** Accessible name for trigger and list. */
    ariaLabel: string
    value: T
    /** Rows and trigger content; the trigger renders the selected row's
     *  content followed by a chevron. */
    options: { value: T; content: ReactNode }[]
    onChange: (value: T) => void
    triggerClassName: string
    listClassName: string
    rowClassName?: string
}) {
    const [open, setOpen] = useState(false)
    const [activeIndex, setActiveIndex] = useState(0)
    const rootRef = useRef<HTMLDivElement>(null)
    const buttonRef = useRef<HTMLButtonElement>(null)

    const selected = options.find((option) => option.value === value)
    const currentActiveIndex = safeActiveIndex(activeIndex, options.length)
    const optionId = (optionValue: T) => `${id}-option-${optionValue}`

    function close(refocus: boolean) {
        setOpen(false)
        if (refocus) buttonRef.current?.focus()
    }

    function toggle() {
        if (options.length === 0) return
        if (open) {
            close(true)
            return
        }
        setActiveIndex(
            Math.max(
                0,
                options.findIndex((option) => option.value === value)
            )
        )
        setOpen(true)
    }

    function select(next: T) {
        onChange(next)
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
                    Math.min(
                        safeActiveIndex(index, options.length) + 1,
                        options.length - 1
                    )
                )
                break
            case 'ArrowUp':
                event.preventDefault()
                setActiveIndex((index) =>
                    Math.max(safeActiveIndex(index, options.length) - 1, 0)
                )
                break
            case 'Home':
                event.preventDefault()
                setActiveIndex(0)
                break
            case 'End':
                event.preventDefault()
                setActiveIndex(options.length - 1)
                break
            case 'Enter':
            case ' ':
                event.preventDefault()
                if (currentActiveIndex >= 0) {
                    select(options[currentActiveIndex].value)
                }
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
                aria-controls={open ? id : undefined}
                aria-activedescendant={
                    open && currentActiveIndex >= 0
                        ? optionId(options[currentActiveIndex].value)
                        : undefined
                }
                aria-label={ariaLabel}
                disabled={options.length === 0}
                className={triggerClassName}
            >
                {selected?.content}
                <svg
                    viewBox="0 0 12 12"
                    aria-hidden="true"
                    className="size-2.5 shrink-0 opacity-60"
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
                    id={id}
                    role="listbox"
                    aria-label={ariaLabel}
                    className={listClassName}
                >
                    {options.map((option, index) => (
                        <li
                            key={option.value}
                            id={optionId(option.value)}
                            role="option"
                            aria-selected={option.value === value}
                            onClick={() => select(option.value)}
                            onMouseMove={() => setActiveIndex(index)}
                            className={cn(
                                'flex cursor-pointer items-center gap-2 px-3 py-1.5 text-sm',
                                currentActiveIndex === index
                                    ? 'bg-surface-hover text-text'
                                    : 'text-text-muted',
                                rowClassName
                            )}
                        >
                            {option.content}
                            {option.value === value && (
                                <span
                                    aria-hidden="true"
                                    className="ml-auto shrink-0 pl-2 text-accent"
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
