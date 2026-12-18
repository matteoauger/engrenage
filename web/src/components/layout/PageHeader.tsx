import type { ReactNode } from 'react'

import { Title } from '../ui/Title'
import { cn } from '../../lib/cn'

export interface PageHeaderProps {
    title: ReactNode
    subtitle?: ReactNode
    subtitleClassName?: string
}

export function PageHeader({
    title,
    subtitle,
    subtitleClassName,
}: PageHeaderProps) {
    return (
        <header>
            <Title level="h1">{title}</Title>
            {subtitle != null && (
                <Title level="sub" className={cn('mt-1', subtitleClassName)}>
                    {subtitle}
                </Title>
            )}
        </header>
    )
}
