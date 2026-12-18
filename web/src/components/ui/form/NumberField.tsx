import { useId, type InputHTMLAttributes } from 'react'

import { cn } from '../../../lib/cn'
import { controlClasses } from './fieldClasses'
import { FieldShell } from './FieldShell'

/**
 * Numeric field with optional field chrome — same API as `TextField`,
 * pinned to `type="number"`. The native increase/decrease spinner buttons
 * are hidden for a cleaner look (keyboard and typing still work as
 * usual). Callers own value parsing and validation (`invalid` / `error`
 * drive the feedback styling); `inline` forwards to `FieldShell`.
 * `className` styles the input itself, while `wrapperClassName` styles the
 * outer field wrapper around the label, description, input, and optional error.
 * The wrapper only exists when a `label` is provided.
 */
export function NumberField({
    label,
    description,
    error,
    invalid,
    inline,
    id,
    className,
    wrapperClassName,
    ...rest
}: {
    label?: string
    description?: string
    error?: React.ReactNode
    invalid?: boolean
    inline?: boolean | 'sm'
    wrapperClassName?: string
} & InputHTMLAttributes<HTMLInputElement>) {
    const autoId = useId()
    const inputId = id ?? autoId
    const control = (
        <input
            id={inputId}
            type="number"
            className={controlClasses({
                invalid,
                className: cn(
                    // Hide the native spin buttons across engines
                    // (WebKit pseudo-elements, `appearance` elsewhere).
                    '[appearance:textfield]',
                    '[&::-webkit-inner-spin-button]:appearance-none',
                    '[&::-webkit-outer-spin-button]:appearance-none',
                    className
                ),
            })}
            aria-invalid={invalid || undefined}
            {...rest}
        />
    )
    if (!label) return control
    return (
        <FieldShell
            label={label}
            description={description}
            htmlFor={inputId}
            inline={inline}
            className={wrapperClassName}
        >
            {control}
            {error && <p className="text-xs text-danger">{error}</p>}
        </FieldShell>
    )
}
