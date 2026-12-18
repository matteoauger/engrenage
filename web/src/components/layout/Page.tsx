import type { ReactNode } from 'react'

import { PageHeader } from './PageHeader'
import { cn } from '../../lib/cn'

export interface PageProps {
    title: ReactNode
    subtitle?: ReactNode
    children: ReactNode
    className?: string
    subtitleClassName?: string
}

/**
 * Standard structure for authenticated pages: a consistent heading followed
 * by page content. Specialized layouts can keep their own composition.
 */
export function Page({
    title,
    subtitle,
    children,
    className,
    subtitleClassName,
}: PageProps) {
    return (
        <div className={cn('flex min-h-0 flex-col gap-6', className)}>
            <PageHeader
                title={title}
                subtitle={subtitle}
                subtitleClassName={subtitleClassName}
            />
            {children}
        </div>
    )
}
