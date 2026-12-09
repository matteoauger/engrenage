import { useEffect, useRef } from 'react'

import { Button } from './ui/Button'
import { Title } from './ui/Title'

/**
 * Small confirmation modal (used for destructive/risky actions like
 * downgrades). Accessible basics: `role="dialog"` + `aria-modal`, Escape
 * and backdrop-click cancel, a minimal Tab trap between the dialog's
 * focusable elements, and the (safe) cancel button focused on open.
 *
 * Fully presentational: callers own the open state and translate the
 * labels.
 */
export function ConfirmDialog({
    open,
    title,
    body,
    confirmLabel,
    cancelLabel,
    tone = 'default',
    onConfirm,
    onCancel,
}: {
    open: boolean
    title: string
    body: string
    confirmLabel: string
    cancelLabel: string
    /** `danger` renders the confirm button in the destructive color. */
    tone?: 'default' | 'danger'
    onConfirm: () => void
    onCancel: () => void
}) {
    const dialogRef = useRef<HTMLDivElement>(null)
    const cancelRef = useRef<HTMLButtonElement>(null)

    // Escape + minimal Tab cycling while open.
    useEffect(() => {
        if (!open) return

        cancelRef.current?.focus()

        function onKeyDown(event: globalThis.KeyboardEvent) {
            if (event.key === 'Escape') {
                event.preventDefault()
                onCancel()
                return
            }
            if (event.key !== 'Tab') return
            const focusables = dialogRef.current?.querySelectorAll<HTMLElement>(
                'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
            )
            if (!focusables || focusables.length === 0) return
            const first = focusables[0]
            const last = focusables[focusables.length - 1]
            const active = document.activeElement
            if (event.shiftKey && active === first) {
                event.preventDefault()
                last.focus()
            } else if (!event.shiftKey && active === last) {
                event.preventDefault()
                first.focus()
            }
        }

        document.addEventListener('keydown', onKeyDown)
        return () => document.removeEventListener('keydown', onKeyDown)
    }, [open, onCancel])

    if (!open) return null

    return (
        <div
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6"
            onClick={onCancel}
        >
            <div
                ref={dialogRef}
                role="dialog"
                aria-modal="true"
                aria-labelledby="confirm-dialog-title"
                aria-describedby="confirm-dialog-body"
                onClick={(event) => event.stopPropagation()}
                className="w-full max-w-sm rounded-lg border bg-surface p-6 shadow-lg"
            >
                <Title
                    level="h2"
                    id="confirm-dialog-title"
                    className="text-lg font-semibold tracking-tight"
                >
                    {title}
                </Title>
                <p
                    id="confirm-dialog-body"
                    className="mt-2 text-sm break-words text-text-muted"
                >
                    {body}
                </p>
                <div className="mt-6 flex justify-end gap-2">
                    <Button
                        ref={cancelRef}
                        variant="secondary"
                        onClick={onCancel}
                    >
                        {cancelLabel}
                    </Button>
                    <Button
                        variant={tone === 'danger' ? 'danger' : 'primary'}
                        onClick={onConfirm}
                    >
                        {confirmLabel}
                    </Button>
                </div>
            </div>
        </div>
    )
}
