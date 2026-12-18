import type { HTMLAttributes, ReactNode } from 'react'

import { cn } from '../../lib/cn'

export interface PageStackProps extends HTMLAttributes<HTMLDivElement> {
    children: ReactNode
}

/** Vertical rhythm for related sections inside a page. */
export function PageStack({ children, className, ...props }: PageStackProps) {
    return (
        <div className={cn('flex flex-col gap-4', className)} {...props}>
            {children}
        </div>
    )
}
