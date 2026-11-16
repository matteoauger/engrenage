import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery } from '@tanstack/react-query'
import { apiGet, ApiError } from '../api/client'
import { useToast } from '../components/toast'
import { cn } from '../lib/cn'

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
            <h3 className="text-sm font-medium text-text-muted">{title}</h3>
            <div className="mt-2">{children}</div>
        </div>
    )
}

export function Dashboard() {
    const { t } = useTranslation()
    const { push } = useToast()

    const health = useQuery({
        queryKey: ['health'],
        queryFn: () => apiGet<HealthResponse>('/health'),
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
                <h1 className="text-2xl font-semibold tracking-tight">
                    {t('dashboard.title')}
                </h1>
                <p className="mt-1 text-sm text-text-muted">
                    {t('dashboard.subtitle')}
                </p>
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

                <StatusCard title={t('dashboard.serverCard')}>
                    <span className="text-sm text-text-muted">
                        {t('dashboard.serverPlaceholder')}
                    </span>
                </StatusCard>

                <StatusCard title={t('dashboard.playersCard')}>
                    <span className="text-sm text-text-muted">
                        {t('dashboard.playersPlaceholder')}
                    </span>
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
