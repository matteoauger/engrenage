import { useState, type RefObject } from 'react'
import { useTranslation } from 'react-i18next'

import type { LogEntry } from '../../api/types'
import { Button } from '../ui/Button'
import {
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeader,
    TableRow,
} from '../ui/Table'

const LEVEL_CLASSES: Record<LogEntry['level'], string> = {
    error: 'border-danger/30 bg-danger/10 text-danger',
    warning: 'border-warning/30 bg-warning/10 text-warning',
    info: 'border-accent/25 bg-accent/10 text-accent',
    debug: 'border-border bg-surface-hover text-text-muted',
}

export function LogEntriesTable({
    entries,
    loading,
    hasOlder,
    hasNewer,
    pageNumber,
    onOlder,
    onNewer,
    scrollRef,
}: {
    entries: LogEntry[]
    loading: boolean
    hasOlder: boolean
    hasNewer: boolean
    pageNumber: number
    onOlder: () => void
    onNewer: () => void
    scrollRef: RefObject<HTMLDivElement | null>
}) {
    const { t } = useTranslation()
    const [expandedIds, setExpandedIds] = useState<Set<number>>(() => new Set())

    function toggleExpanded(id: number) {
        setExpandedIds((current) => {
            const next = new Set(current)
            if (next.has(id)) next.delete(id)
            else next.add(id)
            return next
        })
    }

    return (
        <section
            aria-label={t('logs.title')}
            className="flex min-h-[24rem] min-w-0 flex-1 flex-col overflow-hidden rounded-lg border bg-surface"
        >
            {loading ? (
                <div className="p-8 text-center text-sm text-text-muted">
                    {t('common.loading')}
                </div>
            ) : entries.length === 0 ? (
                <div className="p-8 text-center text-sm text-text-muted">
                    {t('logs.empty')}
                </div>
            ) : (
                <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto">
                    <Table className="min-w-[720px] table-fixed border-collapse">
                        <TableHeader className="sticky top-0 z-10 bg-surface">
                            <TableRow className="border-border">
                                <TableHead className="w-44">
                                    {t('logs.timeColumn')}
                                </TableHead>
                                <TableHead className="w-24">
                                    {t('logs.levelColumn')}
                                </TableHead>
                                <TableHead className="w-56">
                                    {t('logs.sourceColumn')}
                                </TableHead>
                                <TableHead>{t('logs.messageColumn')}</TableHead>
                            </TableRow>
                        </TableHeader>
                        <TableBody>
                            {entries.map((entry) => (
                                <LogRow
                                    key={entry.id}
                                    entry={entry}
                                    expanded={expandedIds.has(entry.id)}
                                    onToggle={() => toggleExpanded(entry.id)}
                                />
                            ))}
                        </TableBody>
                    </Table>
                    <div className="flex items-center justify-center gap-3 border-t border-border p-3">
                        <Button
                            variant="secondary"
                            size="sm"
                            disabled={!hasNewer}
                            onClick={onNewer}
                        >
                            {t('logs.previousPage')}
                        </Button>
                        <span
                            aria-live="polite"
                            className="min-w-20 text-center font-mono text-xs text-text-muted"
                        >
                            {t('logs.pageNumber', { page: pageNumber })}
                        </span>
                        <Button
                            variant="secondary"
                            size="sm"
                            disabled={!hasOlder}
                            onClick={onOlder}
                        >
                            {t('logs.nextPage')}
                        </Button>
                    </div>
                </div>
            )}
        </section>
    )
}

function LogRow({
    entry,
    expanded,
    onToggle,
}: {
    entry: LogEntry
    expanded: boolean
    onToggle: () => void
}) {
    const { t } = useTranslation()

    return (
        <>
            <TableRow
                onClick={onToggle}
                className="cursor-pointer align-top hover:bg-surface-hover/40"
            >
                <TableCell className="whitespace-nowrap font-mono text-xs text-text-muted">
                    {entry.timestamp.replace('T', ' ')}
                </TableCell>
                <TableCell>
                    <span
                        className={`inline-flex rounded border px-1.5 py-0.5 text-[0.65rem] font-semibold uppercase tracking-wide ${LEVEL_CLASSES[entry.level]}`}
                    >
                        {t(`logs.levels.${entry.level}`)}
                    </span>
                </TableCell>
                <TableCell>
                    <span className="block truncate font-medium text-text">
                        {entry.source}
                    </span>
                </TableCell>
                <TableCell>
                    <button
                        type="button"
                        aria-expanded={expanded}
                        onClick={(event) => {
                            event.stopPropagation()
                            onToggle()
                        }}
                        className="block w-full min-w-0 max-w-full text-left text-text focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
                    >
                        <span className="line-clamp-2 break-words">
                            {entry.message || entry.raw}
                        </span>
                    </button>
                </TableCell>
            </TableRow>
            {expanded && (
                <TableRow className="bg-surface-hover/30">
                    <TableCell colSpan={4} className="py-3">
                        <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-md border border-border bg-surface p-3 font-mono text-xs leading-relaxed text-text">
                            {entry.raw}
                            {entry.truncated && (
                                <span className="mt-2 block text-warning">
                                    {t('logs.entryTruncated')}
                                </span>
                            )}
                        </pre>
                    </TableCell>
                </TableRow>
            )}
        </>
    )
}
