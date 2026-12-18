import type { ReactNode } from 'react'

import { Button, type ButtonVariant } from './Button'
import { Title, type TitleLevel } from './Title'
import { cn } from '../../lib/cn'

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
    titleId,
    titleLevel = 'h3',
    description,
    actions = [],
    headerRight,
    titleClassName,
    contentClassName,
    className,
    children,
}: {
    title: ReactNode
    titleId?: string
    titleLevel?: TitleLevel
    description?: ReactNode
    actions?: PanelAction[]
    headerRight?: ReactNode
    titleClassName?: string
    contentClassName?: string
    className?: string
    children: ReactNode
}) {
    return (
        <div
            className={cn(
                'flex flex-col rounded-lg border bg-surface p-4',
                className
            )}
        >
            <div className="flex items-start justify-between gap-2">
                <Title
                    level={titleLevel}
                    id={titleId}
                    className={cn(
                        'text-sm font-medium text-text-muted',
                        titleClassName
                    )}
                >
                    {title}
                </Title>
                {headerRight}
            </div>
            {description && (
                <Title level="sub" className="mt-1 text-xs">
                    {description}
                </Title>
            )}
            {/* Content grows so footer actions stay anchored at the card's
                bottom edge when a parent context stretches the card. */}
            <div className={cn('mt-4 flex-1', contentClassName)}>
                {children}
            </div>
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
