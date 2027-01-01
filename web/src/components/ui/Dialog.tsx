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
    footer,
    children,
}: {
    open: boolean
    title: ReactNode
    description?: ReactNode
    closeLabel: string
    onClose: () => void
    initialFocusRef?: RefObject<HTMLElement | null>
    size?: 'sm' | 'md' | 'lg' | 'xl'
    footer?: ReactNode
    children: ReactNode
}) {
    const titleId = useId()
    const descriptionId = useId()
    const dialogRef = useRef<HTMLDialogElement>(null)
    const closeRef = useRef<HTMLButtonElement>(null)

    useEffect(() => {
        const dialog = dialogRef.current
        if (!open || !dialog) return
        const previouslyFocused =
            document.activeElement instanceof HTMLElement
                ? document.activeElement
                : null
        dialog.showModal()
        ;(initialFocusRef?.current ?? closeRef.current)?.focus()
        return () => {
            if (dialog.open) dialog.close()
            if (previouslyFocused?.isConnected) previouslyFocused.focus()
        }
    }, [initialFocusRef, open])

    if (!open) return null

    return (
        <dialog
            ref={dialogRef}
            className={cn(
                'm-auto max-h-[90svh] w-full rounded-t-2xl border bg-surface p-0 text-text shadow-2xl backdrop:bg-black/50 backdrop:backdrop-blur-[2px] sm:w-[calc(100%-2.5rem)] sm:rounded-2xl',
                footer ? 'overflow-hidden' : 'overflow-y-auto',
                size === 'sm' && 'max-w-sm',
                size === 'md' && 'max-w-md',
                size === 'lg' && 'max-w-2xl',
                size === 'xl' && 'max-w-3xl'
            )}
            aria-labelledby={titleId}
            aria-describedby={description ? descriptionId : undefined}
            onCancel={(event) => {
                event.preventDefault()
                onClose()
            }}
            onClick={(event) => {
                if (event.target !== event.currentTarget) return
                const bounds = event.currentTarget.getBoundingClientRect()
                if (
                    event.clientX < bounds.left ||
                    event.clientX > bounds.right ||
                    event.clientY < bounds.top ||
                    event.clientY > bounds.bottom
                ) {
                    onClose()
                }
            }}
        >
            <div
                className={cn(
                    footer &&
                        'flex max-h-[90svh] min-h-0 flex-col overflow-hidden'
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
                <div
                    className={cn(
                        'dialog-scroll p-4 sm:p-5',
                        footer && 'min-h-0 flex-1 overflow-y-auto'
                    )}
                >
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
                {footer && (
                    <div className="dialog-footer shrink-0 border-t bg-surface px-4 py-3 sm:px-5">
                        {footer}
                    </div>
                )}
            </div>
        </dialog>
    )
}
