import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'
import { Title } from '../ui/Title'

/** A compact instrument-panel group with a semantic heading. */
export function DashboardSection({
    title,
    children,
    columns = 3,
}: {
    title: string
    children: ReactNode
    columns?: 3 | 4
}) {
    return (
        <section className="space-y-3">
            <div className="flex items-center gap-3">
                <Title level="h2" className="whitespace-nowrap">
                    {title}
                </Title>
                <span aria-hidden="true" className="h-px flex-1 bg-border" />
            </div>
            <div
                className={cn(
                    'grid gap-4 sm:grid-cols-2',
                    columns === 4 ? '2xl:grid-cols-4' : 'lg:grid-cols-3'
                )}
            >
                {children}
            </div>
        </section>
    )
}
