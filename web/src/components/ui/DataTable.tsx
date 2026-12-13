import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'

import { cn } from '../../lib/cn'
import { Button } from './Button'

export interface Column<Row> {
    id: string
    header: ReactNode
    cell: (row: Row) => ReactNode
    className?: string
    ariaSort?: 'ascending' | 'descending' | 'none'
}

/**
 * Generic data table: typed columns, client-side pagination (controls
 * appear only past `pageSize`), an optional `<tfoot>` row (one node per
 * column) and an optional empty-state replacement. Deliberately
 * style-neutral so other features (mods…) can restyle via column classes.
 */
export function DataTable<Row>({
    columns,
    rows,
    getRowId,
    pageSize = 25,
    footerCells,
    emptyState,
}: {
    columns: Column<Row>[]
    rows: Row[]
    getRowId: (row: Row) => string
    pageSize?: number
    footerCells?: ReactNode[]
    emptyState?: ReactNode
}) {
    const { t } = useTranslation()

    const pageCount = Math.max(1, Math.ceil(rows.length / pageSize))
    const [rawPage, setPage] = useState(1)
    // Derived clamp: deleting rows on the last page must not strand the
    // view on an empty page.
    const page = Math.min(rawPage, pageCount)
    const paginated = rows.slice((page - 1) * pageSize, page * pageSize)

    if (rows.length === 0 && emptyState !== undefined) {
        return <>{emptyState}</>
    }

    return (
        <div>
            {/* Horizontal scroll for narrow screens: today's tables fit,
                but future feature tables must not blow out the layout. */}
            <div className="overflow-x-auto">
                <table className="w-full text-sm">
                    <thead>
                        <tr className="border-b text-left text-xs text-text-muted">
                            {columns.map((column) => (
                                <th
                                    key={column.id}
                                    scope="col"
                                    aria-sort={column.ariaSort}
                                    className={cn(
                                        'px-3 py-2 font-medium',
                                        column.className
                                    )}
                                >
                                    {column.header}
                                </th>
                            ))}
                        </tr>
                    </thead>
                    <tbody>
                        {paginated.map((row) => (
                            <tr
                                key={getRowId(row)}
                                className="border-b border-border/60 last:border-b-0"
                            >
                                {columns.map((column) => (
                                    <td
                                        key={column.id}
                                        className={cn(
                                            'px-3 py-2',
                                            column.className
                                        )}
                                    >
                                        {column.cell(row)}
                                    </td>
                                ))}
                            </tr>
                        ))}
                    </tbody>
                    {footerCells && footerCells.length > 0 && (
                        <tfoot>
                            <tr className="border-t text-xs text-text-muted">
                                {footerCells.map((cell, index) => (
                                    <td
                                        key={index}
                                        className={cn(
                                            'px-3 py-2',
                                            index > 0 && 'text-right'
                                        )}
                                    >
                                        {cell}
                                    </td>
                                ))}
                            </tr>
                        </tfoot>
                    )}
                </table>
            </div>
            {rows.length > pageSize && (
                <div className="mt-3 flex items-center justify-end gap-2 text-xs text-text-muted">
                    <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => setPage(page - 1)}
                        disabled={page === 1}
                    >
                        {t('common.previous')}
                    </Button>
                    <span>
                        {t('table.pageOf', {
                            current: page,
                            total: pageCount,
                        })}
                    </span>
                    <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => setPage(page + 1)}
                        disabled={page === pageCount}
                    >
                        {t('common.next')}
                    </Button>
                </div>
            )}
        </div>
    )
}
