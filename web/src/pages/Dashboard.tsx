import { useEffect } from 'react'
import { Link } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useQuery } from '@tanstack/react-query'
import { apiGet, ApiError } from '../api/client'
import { endpoints } from '../api/endpoints'
import { useToast } from '../components/toast'
import { ServerStatusCard } from '../components/dashboard/ServerStatusCard'
import { cn } from '../lib/cn'
import { Title } from '../components/ui/Title'

interface HealthResponse {
    status: string
}

function StatusCard({
    title,
    children,
}: {
    title: string
    children: React.ReactNode
}) {
    return (
        <div className="rounded-lg border bg-surface p-4">
            <Title level="h3" className="text-sm font-medium text-text-muted">
                {title}
            </Title>
            <div className="mt-2">{children}</div>
        </div>
    )
}

export function Dashboard() {
    const { t } = useTranslation()
    const { push } = useToast()

    const health = useQuery({
        queryKey: ['health'],
        queryFn: () => apiGet<HealthResponse>(endpoints.health),
        retry: 1,
    })

    useEffect(() => {
        if (!health.isError) return
        const error = health.error as ApiError
        push({
            variant: 'error',
            title: t('dashboard.backendUnreachableToast'),
            detail:
                error instanceof ApiError
                    ? error.message
                    : t('dashboard.unknownError'),
        })
    }, [health.isError, health.error, push, t])

    const backendUp = health.isSuccess

    return (
        <div className="flex flex-col gap-6">
            <div>
                <Title level="h1">{t('dashboard.title')}</Title>
                <Title level="sub" className="mt-1">
                    {t('dashboard.subtitle')}
                </Title>
            </div>

            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                <StatusCard title={t('dashboard.backendCard')}>
                    {health.isPending ? (
                        <span className="text-sm text-text-muted">
                            {t('dashboard.checking')}
                        </span>
                    ) : (
                        <span className="inline-flex items-center gap-2 text-sm">
                            <span
                                className={cn(
                                    'size-2 rounded-full',
                                    backendUp ? 'bg-success' : 'bg-danger'
                                )}
                            />
                            {backendUp
                                ? t('dashboard.reachable')
                                : t('dashboard.unreachable')}
                        </span>
                    )}
                </StatusCard>

                <ServerStatusCard title={t('dashboard.serverCard')} />

                <StatusCard title={t('dashboard.playersCard')}>
                    <p className="text-sm text-text-muted">
                        {t('dashboard.playersPlaceholder')}
                    </p>
                    <Link
                        to="/players"
                        className="mt-3 inline-flex rounded-sm text-sm font-medium text-accent hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
                    >
                        {t('dashboard.playersLink')}
                        <span className="ml-1" aria-hidden="true">
                            →
                        </span>
                    </Link>
                </StatusCard>
            </div>

            <div className="rounded-lg border border-dashed bg-surface/50 p-6 text-center sm:p-10">
                <p className="font-medium">{t('dashboard.emptyTitle')}</p>
                <p className="mt-1 text-sm text-text-muted">
                    {t('dashboard.emptyBody')}
                </p>
            </div>
        </div>
    )
}
