import type { ReactNode } from 'react'

import { cn } from '../../../lib/cn'
import { hintClasses, labelClasses } from './fieldClasses'

/**
 * Layout primitive for all form fields: label, optional description and
 * the control slot. Every control links the label through `htmlFor`
 * (inputs directly; composite controls like the switch pass their
 * control's id — a `<button>` is a labelable element, so the label
 * association also provides its accessible name and click-to-toggle).
 *
 * `inline` switches to a row layout — label block on the left, control on
 * the right: `true` at every breakpoint, `'sm'` from the `sm:` breakpoint
 * up (phones stay stacked, per the mobile-first rule).
 */
export function FieldShell({
    label,
    description,
    htmlFor,
    inline,
    inlineAlign = 'start',
    className,
    children,
}: {
    label: ReactNode
    description?: ReactNode
    htmlFor?: string
    inline?: boolean | 'sm'
    inlineAlign?: 'start' | 'center'
    className?: string
    children: ReactNode
}) {
    const labelBlock = (
        <>
            <label htmlFor={htmlFor} className={labelClasses}>
                {label}
            </label>
            {description && <p className={hintClasses}>{description}</p>}
        </>
    )

    if (!inline) {
        return (
            <div className={cn('flex flex-col gap-1', className)}>
                {labelBlock}
                {children}
            </div>
        )
    }

    return (
        <div
            className={cn(
                inline === true
                    ? cn(
                          'flex justify-between gap-4',
                          inlineAlign === 'center'
                              ? 'items-center'
                              : 'items-start'
                      )
                    : cn(
                          'flex flex-col gap-1 sm:flex-row sm:justify-between sm:gap-4',
                          inlineAlign === 'center'
                              ? 'sm:items-center'
                              : 'sm:items-start'
                      ),
                className
            )}
        >
            <div className="flex flex-col gap-1">{labelBlock}</div>
            {children}
        </div>
    )
}
