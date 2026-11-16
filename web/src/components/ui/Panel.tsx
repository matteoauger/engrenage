import type { ReactNode } from 'react'

import { Button, type ButtonVariant } from './Button'

export interface PanelAction {
    label: ReactNode
    onClick: () => void
    variant: Extract<ButtonVariant, 'primary' | 'secondary'>
    disabled?: boolean
    /** Appended last: full CSS override escape hatch (danger styling…). */
    className?: string
}

/**
 * Generic panel card: title, description, arbitrary content and a footer
 * row of action buttons (right-aligned on desktop; stacked full-width on
 * mobile — `col-reverse` keeps the primary button on top). Buttons are
 * declared, not composed — variants map onto the shared `Button` component
 * and `className` overrides them.
 */
export function Panel({
    title,
    description,
    actions = [],
    children,
}: {
    title: ReactNode
    description?: ReactNode
    actions?: PanelAction[]
    children: ReactNode
}) {
    return (
        <div className="flex flex-col rounded-lg border bg-surface p-4">
            <h3 className="text-sm font-medium text-text-muted">{title}</h3>
            {description && (
                <p className="mt-1 text-xs text-text-muted">{description}</p>
            )}
            {/* Content grows so footer actions stay anchored at the card's
                bottom edge when a parent context stretches the card. */}
            <div className="mt-4 flex-1">{children}</div>
            {actions.length > 0 && (
                <div className="mt-4 flex flex-col-reverse gap-2 *:w-full sm:flex-row sm:justify-end sm:*:w-auto">
                    {actions.map((action, index) => (
                        <Button
                            key={index}
                            variant={action.variant}
                            disabled={action.disabled}
                            onClick={action.onClick}
                            className={action.className}
                        >
                            {action.label}
                        </Button>
                    ))}
                </div>
            )}
        </div>
    )
}
