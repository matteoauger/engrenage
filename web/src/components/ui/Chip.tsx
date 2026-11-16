import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export type ChipTone = 'success' | 'warning' | 'danger' | 'neutral'

const TONE_CLASSES: Record<ChipTone, string> = {
    success: 'border-success/40 bg-success/10 text-success',
    warning: 'border-warning/40 bg-warning/10 text-warning',
    danger: 'border-danger/40 bg-danger/10 text-danger',
    neutral: 'border-border bg-surface text-text-muted',
}

/** Small boxed label ("In use", "Recommended", …). Tone colors the border
 *  and text; `className` overrides anything via tailwind-merge. */
export function Chip({
    tone,
    children,
    className,
}: {
    tone: ChipTone
    children: ReactNode
    className?: string
}) {
    return (
        <span
            className={cn(
                'shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-medium whitespace-nowrap',
                TONE_CLASSES[tone],
                className
            )}
        >
            {children}
        </span>
    )
}
