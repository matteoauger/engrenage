import { useId, type SelectHTMLAttributes } from 'react'

import { controlClasses } from './fieldClasses'
import { FieldShell } from './FieldShell'

export interface SelectOption {
    value: string
    label: string
}

/**
 * Native select with the same label, description, and control styling as
 * the other design-system form fields. `className` styles the select itself;
 * `wrapperClassName` styles the outer field wrapper containing its label,
 * description, and select. The wrapper only exists when a `label` is provided.
 */
export function SelectField({
    label,
    description,
    options,
    inline,
    inlineAlign,
    id,
    className,
    wrapperClassName,
    ...rest
}: {
    label?: string
    description?: string
    options: SelectOption[]
    inline?: boolean | 'sm'
    inlineAlign?: 'start' | 'center'
    wrapperClassName?: string
} & SelectHTMLAttributes<HTMLSelectElement>) {
    const autoId = useId()
    const selectId = id ?? autoId
    const control = (
        <select
            id={selectId}
            className={controlClasses({ className })}
            {...rest}
        >
            {options.map((option) => (
                <option key={option.value} value={option.value}>
                    {option.label}
                </option>
            ))}
        </select>
    )

    if (!label) return control
    return (
        <FieldShell
            label={label}
            description={description}
            htmlFor={selectId}
            inline={inline}
            inlineAlign={inlineAlign}
            className={wrapperClassName}
        >
            {control}
        </FieldShell>
    )
}
