import type { ButtonHTMLAttributes, ReactNode, Ref } from 'react'

import {
    buttonClasses,
    type ButtonSize,
    type ButtonVariant,
} from './buttonClasses'

export type { ButtonSize, ButtonVariant }

export function Button({
    variant,
    size,
    className,
    type = 'button',
    disabled,
    onClick,
    ref,
    children,
    ...rest
}: {
    variant: ButtonVariant
    size?: ButtonSize
    className?: string
    children: ReactNode
    ref?: Ref<HTMLButtonElement>
} & Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'className'>) {
    return (
        <button
            ref={ref}
            type={type}
            disabled={disabled}
            onClick={onClick}
            className={buttonClasses({ variant, size, className })}
            {...rest}
        >
            {children}
        </button>
    )
}
