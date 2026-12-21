import { Panel } from '../ui/Panel'
import { MetricRing } from './MetricRing'

interface DashboardGaugeCardProps {
    title: string
    percent: number | null
    value: string
    label: string
    detail?: string
    freshness?: string
}

/** Shared process-capacity gauge; the number remains readable without the ring. */
export function DashboardGaugeCard({
    title,
    percent,
    value,
    label,
    detail,
    freshness,
}: DashboardGaugeCardProps) {
    return (
        <Panel title={title} contentClassName="mt-3">
            <div className="flex items-center gap-5">
                <MetricRing name={title} percent={percent} value={value}>
                    {value}
                </MetricRing>
                <div className="min-w-0 space-y-1">
                    <p className="text-sm font-medium text-text">{label}</p>
                    {detail && (
                        <p className="text-xs leading-relaxed text-text-muted">
                            {detail}
                        </p>
                    )}
                </div>
            </div>
            {freshness && (
                <p className="mt-3 text-xs text-text-muted">{freshness}</p>
            )}
        </Panel>
    )
}
