import { useEffect, useState } from 'react'
import { Link } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useQuery } from '@tanstack/react-query'
import { apiGet, ApiError } from '../api/client'
import { endpoints } from '../api/endpoints'
import { useToast } from '../components/toast'
import { ServerStatusCard } from '../components/dashboard/ServerStatusCard'
import { DashboardMetricCard } from '../components/dashboard/DashboardMetricCard'
import { DashboardSection } from '../components/dashboard/DashboardSection'
import { DashboardGaugeCard } from '../components/dashboard/DashboardGaugeCard'
import { TemporalStormCard } from '../components/dashboard/TemporalStormCard'
import { Page } from '../components/layout/Page'
import { PageStack } from '../components/layout/PageStack'
import { Panel } from '../components/ui/Panel'
import type { ServerMetricsResponse } from '../api/types'
import { formatResidentMemory } from '../lib/formatResidentMemory'
import { formatCpuUsage } from '../lib/formatCpuUsage'
import { formatMemoryUsage } from '../lib/formatMemoryUsage'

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
        <Panel title={title} contentClassName="mt-2">
            {children}
        </Panel>
    )
}

export function Dashboard() {
    const { t } = useTranslation()
    const { push } = useToast()
    const [now, setNow] = useState<number | null>(null)
    useEffect(() => {
        const timer = window.setInterval(() => setNow(Date.now()), 1000)
        return () => window.clearInterval(timer)
    }, [])
    const metricIsStale = (
        observedAtMs: number | null | undefined,
        maxAgeMs: number
    ) => observedAtMs != null && now !== null && now - observedAtMs > maxAgeMs
    const staleLabel = (
        observedAtMs: number | null | undefined,
        maxAgeMs: number
    ) =>
        metricIsStale(observedAtMs, maxAgeMs)
            ? t('dashboard.metricStale')
            : undefined

    const health = useQuery({
        queryKey: ['health'],
        queryFn: () => apiGet<HealthResponse>(endpoints.health),
        retry: 1,
    })
    const metrics = useQuery({
        queryKey: ['dashboard', 'metrics'],
        queryFn: () => apiGet<ServerMetricsResponse>(endpoints.server.metrics),
        refetchInterval: 1000,
        refetchIntervalInBackground: false,
        staleTime: 500,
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

    const cpu = formatCpuUsage(
        metrics.data?.process?.cpuPercent,
        metrics.data?.process?.cpuCapacityCores
    )
    const memory = formatMemoryUsage(
        metrics.data?.process?.residentBytes,
        metrics.data?.process?.memoryCapacityBytes
    )

    return (
        <Page title={t('dashboard.title')} subtitle={t('dashboard.subtitle')}>
            <PageStack>
                <DashboardSection
                    title={t('dashboard.gameServerSection')}
                    columns={4}
                >
                    <ServerStatusCard title={t('dashboard.serverCard')} />

                    <StatusCard title={t('dashboard.playersCard')}>
                        <p className="font-mono text-2xl font-semibold tabular-nums text-text">
                            {metrics.data?.playersOnline ??
                                t('dashboard.playersUnknown')}
                        </p>
                        {metrics.data?.playersOnline != null && (
                            <p className="mt-1 text-xs text-text-muted">
                                {t('dashboard.onlinePlayers')}
                                {metricIsStale(
                                    metrics.data.playersObservedAtMs,
                                    5_000
                                ) && ` · ${t('dashboard.metricStale')}`}
                            </p>
                        )}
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
                    <DashboardGaugeCard
                        title={t('dashboard.cpuCard')}
                        percent={cpu ? Number.parseFloat(cpu.percent) : null}
                        value={cpu?.percent ?? '—'}
                        label={t('dashboard.processCpuShare')}
                        detail={
                            cpu
                                ? t('dashboard.cpuDetail', {
                                      used: cpu.usedCores,
                                      capacity: cpu.capacityCores,
                                  })
                                : undefined
                        }
                        freshness={
                            cpu
                                ? staleLabel(
                                      metrics.data?.process?.observedAtMs,
                                      5_000
                                  )
                                : undefined
                        }
                    />
                    <DashboardGaugeCard
                        title={t('dashboard.ramCard')}
                        percent={memory?.percent ?? null}
                        value={memory?.percentLabel ?? '—'}
                        label={t('dashboard.processRamShare')}
                        detail={
                            memory
                                ? t('dashboard.ramUsageDetail', {
                                      used: memory.used,
                                      capacity: memory.capacity,
                                  })
                                : metrics.data?.process
                                  ? t('dashboard.ramCapacityUnavailable', {
                                        used: formatResidentMemory(
                                            metrics.data.process.residentBytes
                                        ),
                                    })
                                  : undefined
                        }
                        freshness={
                            metrics.data?.process
                                ? staleLabel(
                                      metrics.data.process.observedAtMs,
                                      5_000
                                  )
                                : undefined
                        }
                    />
                </DashboardSection>

                <DashboardSection title={t('dashboard.worldSection')}>
                    <DashboardMetricCard
                        title={t('dashboard.gameTimeCard')}
                        value={metrics.data?.gameTime?.value ?? '—'}
                        detail={staleLabel(
                            metrics.data?.gameTime?.observedAtMs,
                            90_000
                        )}
                    />

                    <TemporalStormCard
                        storm={metrics.data?.temporalStorm ?? null}
                        freshness={staleLabel(
                            metrics.data?.temporalStorm?.observedAtMs,
                            3 * 60_000
                        )}
                    />

                    <DashboardMetricCard
                        title={t('dashboard.worldModeCard')}
                        value={
                            metrics.data?.worldMode
                                ? t(
                                      `dashboard.worldModes.${metrics.data.worldMode.value}`
                                  )
                                : '—'
                        }
                        detail={
                            metrics.data?.worldMode
                                ? staleLabel(
                                      metrics.data.worldMode.observedAtMs,
                                      5 * 60_000
                                  )
                                : undefined
                        }
                    />
                </DashboardSection>
            </PageStack>
        </Page>
    )
}
