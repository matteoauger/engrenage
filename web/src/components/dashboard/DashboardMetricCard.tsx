import { Panel } from '../ui/Panel'

interface DashboardMetricCardProps {
    title: string
    value: string
    detail?: string
}

export function DashboardMetricCard({
    title,
    value,
    detail,
}: DashboardMetricCardProps) {
    return (
        <Panel title={title} contentClassName="mt-2">
            <p className="break-words font-mono text-2xl font-semibold tabular-nums text-text">
                {value}
            </p>
            {detail && <p className="mt-1 text-xs text-text-muted">{detail}</p>}
        </Panel>
    )
}
