import type { ReactNode } from 'react'

/** Visual scale and accessible exact reading are deliberately separate. */
export function MetricRing({
    name,
    percent,
    value,
    color = 'var(--accent)',
    children,
}: {
    name: string
    percent: number | null
    value: string
    color?: string
    children: ReactNode
}) {
    const fill =
        percent == null || !Number.isFinite(percent)
            ? null
            : Math.min(100, Math.max(0, percent))
    return (
        <div
            role={fill == null ? undefined : 'meter'}
            aria-label={fill == null ? undefined : name}
            aria-valuemin={fill == null ? undefined : 0}
            aria-valuemax={fill == null ? undefined : 100}
            aria-valuenow={fill ?? undefined}
            aria-valuetext={fill == null ? undefined : value}
            className="relative grid size-28 shrink-0 place-items-center rounded-full p-1.5"
            style={{
                background:
                    fill == null
                        ? 'var(--border)'
                        : `conic-gradient(${color} ${fill}%, var(--border) 0)`,
            }}
        >
            <div className="grid size-full place-items-center rounded-full bg-surface">
                <span
                    aria-hidden={fill != null}
                    className="font-mono text-xl font-semibold tabular-nums text-text"
                >
                    {children}
                </span>
            </div>
        </div>
    )
}
