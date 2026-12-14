import { useId, type SelectHTMLAttributes } from 'react'

import { controlClasses } from './fieldClasses'
import { FieldShell } from './FieldShell'

export interface SelectOption {
    value: string
    label: string
}

/** Native select with the same label, description, and control styling as
 *  the other design-system form fields. */
export function SelectField({
    label,
    description,
    options,
    id,
    className,
    ...rest
}: {
    label?: string
    description?: string
    options: SelectOption[]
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
        <FieldShell label={label} description={description} htmlFor={selectId}>
            {control}
        </FieldShell>
    )
}
