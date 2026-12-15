import { useId, type InputHTMLAttributes, type Ref } from 'react'

import { controlClasses } from './fieldClasses'
import { FieldShell } from './FieldShell'

/**
 * Text field (text, password, …) with optional field chrome: when `label`
 * is given the input control is wrapped in a `FieldShell` whose label is
 * linked to a generated (or caller-supplied) `id`. `error` renders a
 * danger hint below the control (field-level validation feedback);
 * `invalid` restyles the border. `inline` forwards to `FieldShell`
 * (label left, control right).
 */
export function TextField({
    label,
    description,
    error,
    invalid,
    inline,
    id,
    className,
    ref,
    ...rest
}: {
    label?: string
    description?: string
    error?: React.ReactNode
    invalid?: boolean
    inline?: boolean | 'sm'
    ref?: Ref<HTMLInputElement>
} & InputHTMLAttributes<HTMLInputElement>) {
    const autoId = useId()
    const inputId = id ?? autoId
    const control = (
        <input
            id={inputId}
            ref={ref}
            className={controlClasses({ invalid, className })}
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
        >
            {control}
            {error && <p className="text-xs text-danger">{error}</p>}
        </FieldShell>
    )
}
