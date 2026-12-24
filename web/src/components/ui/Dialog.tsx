import { useEffect, useId, useRef } from 'react'
import type { ReactNode, RefObject } from 'react'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faXmark } from '@fortawesome/free-solid-svg-icons'

import { Button } from './Button'
import { Title } from './Title'
import { cn } from '../../lib/cn'

export function Dialog({
    open,
    title,
    description,
    closeLabel,
    onClose,
    initialFocusRef,
    size = 'md',
    children,
}: {
    open: boolean
    title: ReactNode
    description?: ReactNode
    closeLabel: string
    onClose: () => void
    initialFocusRef?: RefObject<HTMLElement | null>
    size?: 'sm' | 'md' | 'lg'
    children: ReactNode
}) {
    const titleId = useId()
    const descriptionId = useId()
    const dialogRef = useRef<HTMLDivElement>(null)
    const closeRef = useRef<HTMLButtonElement>(null)
    const onCloseRef = useRef(onClose)

    useEffect(() => {
        onCloseRef.current = onClose
    }, [onClose])

    useEffect(() => {
        if (!open) return

        const previouslyFocused =
            document.activeElement instanceof HTMLElement
                ? document.activeElement
                : null
        const focusTarget = initialFocusRef?.current ?? closeRef.current
        focusTarget?.focus()

        function onKeyDown(event: KeyboardEvent) {
            if (event.key === 'Escape') {
                event.preventDefault()
                onCloseRef.current()
                return
            }
            if (event.key !== 'Tab') return

            const focusables = dialogRef.current?.querySelectorAll<HTMLElement>(
                'button:not(:disabled):not([aria-disabled="true"]), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"]):not([aria-disabled="true"])'
            )
            if (!focusables?.length) {
                event.preventDefault()
                dialogRef.current?.focus()
                return
            }

            const first = focusables[0]
            const last = focusables[focusables.length - 1]
            const active = document.activeElement
            if (
                event.shiftKey &&
                (active === first || !dialogRef.current?.contains(active))
            ) {
                event.preventDefault()
                last.focus()
            } else if (
                !event.shiftKey &&
                (active === last || !dialogRef.current?.contains(active))
            ) {
                event.preventDefault()
                first.focus()
            }
        }

        document.addEventListener('keydown', onKeyDown)
        return () => {
            document.removeEventListener('keydown', onKeyDown)
            if (previouslyFocused?.isConnected) previouslyFocused.focus()
        }
    }, [initialFocusRef, open])

    if (!open) return null

    return (
        <div
            className="fixed inset-0 z-[70] flex items-end justify-center bg-black/50 p-0 backdrop-blur-[2px] sm:items-center sm:p-5"
            onClick={(event) => {
                if (event.target === event.currentTarget) onClose()
            }}
        >
            <div
                ref={dialogRef}
                role="dialog"
                aria-modal="true"
                aria-labelledby={titleId}
                aria-describedby={description ? descriptionId : undefined}
                tabIndex={-1}
                className={cn(
                    'max-h-[90svh] w-full overflow-y-auto rounded-t-2xl border bg-surface shadow-2xl sm:rounded-2xl',
                    size === 'sm' && 'max-w-sm',
                    size === 'md' && 'max-w-md',
                    size === 'lg' && 'max-w-2xl'
                )}
            >
                <div className="flex items-start justify-between gap-4 border-b px-4 py-3 sm:px-5">
                    <Title
                        id={titleId}
                        level="h2"
                        className="min-w-0 text-lg font-semibold"
                    >
                        {title}
                    </Title>
                    <Button
                        ref={closeRef}
                        variant="ghost"
                        size="sm"
                        onClick={onClose}
                        aria-label={closeLabel}
                        className="size-8 shrink-0 p-0"
                    >
                        <FontAwesomeIcon icon={faXmark} aria-hidden="true" />
                    </Button>
                </div>
                <div className="p-4 sm:p-5">
                    {description && (
                        <p
                            id={descriptionId}
                            className="mb-4 text-sm break-words text-text-muted"
                        >
                            {description}
                        </p>
                    )}
                    {children}
                </div>
            </div>
        </div>
    )
}
