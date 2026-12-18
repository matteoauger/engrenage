import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'
import { Title } from './Title'

export interface StatusMessageProps {
    status: ReactNode
    title: ReactNode
    description: ReactNode
    children?: ReactNode
    tone?: 'neutral' | 'danger'
    className?: string
    descriptionClassName?: string
}

/** Centered status or error content, with page-specific actions as children. */
export function StatusMessage({
    status,
    title,
    description,
    children,
    tone = 'neutral',
    className,
    descriptionClassName,
}: StatusMessageProps) {
    return (
        <section
            className={cn(
                'flex flex-col items-center justify-center gap-3 text-center',
                className
            )}
        >
            <p
                className={cn(
                    'text-6xl font-semibold',
                    tone === 'danger' ? 'text-danger/60' : 'text-text-muted/40'
                )}
            >
                {status}
            </p>
            <Title level="h1" className="text-xl">
                {title}
            </Title>
            <p
                className={cn(
                    'max-w-md text-sm text-text-muted',
                    descriptionClassName
                )}
            >
                {description}
            </p>
            {children}
        </section>
    )
}
