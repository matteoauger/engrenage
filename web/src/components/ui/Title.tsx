import {
    createElement,
    type ElementType,
    type HTMLAttributes,
    type ReactNode,
} from 'react'

import { cn } from '../../lib/cn'

export type TitleLevel = 'h1' | 'h2' | 'h3' | 'h4' | 'h5' | 'h6' | 'sub'

const ELEMENT_BY_LEVEL: Record<TitleLevel, ElementType> = {
    h1: 'h1',
    h2: 'h2',
    h3: 'h3',
    h4: 'h4',
    h5: 'h5',
    h6: 'h6',
    sub: 'p',
}

const CLASSES_BY_LEVEL: Record<TitleLevel, string> = {
    h1: 'text-2xl font-semibold tracking-tight',
    h2: 'text-lg font-semibold tracking-tight',
    h3: 'text-base font-semibold',
    h4: 'text-sm font-semibold',
    h5: 'text-sm font-medium',
    h6: 'text-xs font-semibold',
    sub: 'text-sm text-text-muted',
}

export interface TitleProps extends Omit<
    HTMLAttributes<HTMLElement>,
    'className'
> {
    level: TitleLevel
    className?: string
    children: ReactNode
}

/**
 * Design-system heading primitive. Heading levels render their matching
 * semantic element; `sub` renders a supporting paragraph.
 */
export function Title({ level, className, children, ...rest }: TitleProps) {
    return createElement(
        ELEMENT_BY_LEVEL[level],
        {
            ...rest,
            className: cn(CLASSES_BY_LEVEL[level], className),
        },
        children
    )
}
