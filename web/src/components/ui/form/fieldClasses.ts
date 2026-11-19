import { cn } from '../../../lib/cn'

/** Label of a form field (inside `FieldShell`). */
export const labelClasses = 'text-sm font-medium'

/** Hint/description text of a form field. */
export const hintClasses = 'text-xs text-text-muted'

/** Shared control styling for every input-like field control. `invalid`
 *  switches the border to the danger color; `className` appends last. */
export function controlClasses({
    invalid = false,
    className,
}: {
    invalid?: boolean
    className?: string
} = {}): string {
    return cn(
        'rounded-md border bg-bg px-3 py-2 text-sm outline-none focus:border-accent',
        invalid && 'border-danger focus:border-danger',
        className
    )
}
