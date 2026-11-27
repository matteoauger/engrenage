import { useId } from 'react'

import { FieldShell } from './FieldShell'

/**
 * Accessible switch field: `role="switch"` button composed onto the
 * inline `FieldShell` (label block left, switch right, at every
 * breakpoint). The switch's `id` is linked through the label's `htmlFor`
 * — a `<button>` is a labelable element, so the association provides the
 * accessible name and toggles on label click. `saving` disables the
 * control while its change is in flight.
 */
export function ToggleField({
    label,
    description,
    checked,
    onChange,
    disabled,
    saving,
}: {
    label: string
    description?: string
    checked: boolean
    onChange: (checked: boolean) => void
    disabled?: boolean
    saving?: boolean
}) {
    const switchId = useId()
    const inactive = disabled === true || saving === true

    return (
        <FieldShell
            inline
            label={label}
            description={description}
            htmlFor={switchId}
        >
            <button
                type="button"
                id={switchId}
                role="switch"
                aria-checked={checked}
                aria-busy={saving || undefined}
                disabled={inactive}
                onClick={() => onChange(!checked)}
                className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-default disabled:opacity-50 ${
                    checked ? 'bg-accent' : 'bg-text-muted/40'
                }`}
            >
                <span
                    aria-hidden="true"
                    className={`absolute left-0.5 top-0.5 size-4 rounded-full bg-white shadow-sm transition-transform ${
                        checked ? 'translate-x-4' : 'translate-x-0'
                    }`}
                />
            </button>
        </FieldShell>
    )
}
