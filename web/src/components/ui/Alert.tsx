import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export type AlertTone = 'danger' | 'warning' | 'info' | 'success'

const TONE_CLASSES: Record<AlertTone, string> = {
    danger: 'border-danger/40 bg-danger/10 text-danger',
    warning: 'border-warning/40 bg-warning/10 text-warning',
    info: 'border-accent/40 bg-accent/10 text-text',
    success: 'border-success/40 bg-success/10 text-success',
}

/**
 * Inline `role="alert"` banner for form errors, warnings and notices —
 * the single styled implementation of the box that pages used to
 * hand-roll. Text content is the caller's (translated) responsibility.
 */
export function Alert({
    tone = 'info',
    className,
    children,
}: {
    tone?: AlertTone
    className?: string
    children: ReactNode
}) {
    return (
        <div
            role="alert"
            className={cn(
                'rounded-md border px-3 py-2 text-sm',
                TONE_CLASSES[tone],
                className
            )}
        >
            {children}
        </div>
    )
}
