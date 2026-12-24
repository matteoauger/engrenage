import { cn } from '../../lib/cn'

export type ButtonVariant =
    'primary' | 'secondary' | 'danger' | 'ghost' | 'link'
export type ButtonSize = 'md' | 'sm'

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
    primary:
        'bg-accent text-accent-contrast hover:bg-accent-hover disabled:hover:bg-accent',
    secondary: 'border text-text hover:bg-surface-hover',
    danger: 'bg-danger text-white hover:opacity-90',
    ghost: 'text-text hover:bg-surface-hover',
    link: 'bg-transparent text-accent underline-offset-4 hover:bg-transparent hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
}

const SIZE_CLASSES: Record<ButtonSize, string> = {
    md: 'px-4 py-2 text-sm',
    sm: 'px-3 py-1.5 text-xs',
}

export function buttonClasses({
    variant,
    size = 'md',
    className,
}: {
    variant: ButtonVariant
    size?: ButtonSize
    className?: string
}): string {
    return cn(
        'inline-flex items-center justify-center gap-1.5 rounded-md font-medium disabled:opacity-50 cursor-pointer disabled:cursor-default',
        VARIANT_CLASSES[variant],
        SIZE_CLASSES[size],
        className
    )
}
