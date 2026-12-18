import type { ReactNode } from 'react'

import { Title } from '../ui/Title'

export interface AuthPageLayoutProps {
    title: ReactNode
    subtitle: ReactNode
    children: ReactNode
    topRight?: ReactNode
}

/** Centered card layout for unauthenticated and forced-auth flows. */
export function AuthPageLayout({
    title,
    subtitle,
    children,
    topRight,
}: AuthPageLayoutProps) {
    return (
        <div className="relative flex h-svh items-center justify-center bg-bg p-6">
            {topRight && (
                <div className="absolute right-4 top-4">{topRight}</div>
            )}
            <section className="w-full max-w-sm rounded-lg border bg-surface p-6 shadow-sm">
                <header>
                    <Title level="h1" className="text-xl">
                        {title}
                    </Title>
                    <Title level="sub" className="mt-1">
                        {subtitle}
                    </Title>
                </header>
                {children}
            </section>
        </div>
    )
}
