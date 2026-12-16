import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'

import { cn } from '../../lib/cn'
import { Button } from './Button'
import {
    Table,
    TableBody,
    TableCell,
    TableFooter,
    TableHead,
    TableHeader,
    TableRow,
} from './Table'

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
 * column) and an optional empty-state replacement. It uses the shared Table
 * primitives so dashboard tables keep a consistent visual treatment.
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
                <Table>
                    <TableHeader>
                        <TableRow className="border-border">
                            {columns.map((column) => (
                                <TableHead
                                    key={column.id}
                                    scope="col"
                                    aria-sort={column.ariaSort}
                                    className={column.className}
                                >
                                    {column.header}
                                </TableHead>
                            ))}
                        </TableRow>
                    </TableHeader>
                    <TableBody>
                        {paginated.map((row) => (
                            <TableRow key={getRowId(row)}>
                                {columns.map((column) => (
                                    <TableCell
                                        key={column.id}
                                        className={cn(column.className)}
                                    >
                                        {column.cell(row)}
                                    </TableCell>
                                ))}
                            </TableRow>
                        ))}
                    </TableBody>
                    {footerCells && footerCells.length > 0 && (
                        <TableFooter>
                            <TableRow className="border-border border-b-0">
                                {footerCells.map((cell, index) => (
                                    <TableCell
                                        key={index}
                                        className={cn(
                                            index > 0 && 'text-right'
                                        )}
                                    >
                                        {cell}
                                    </TableCell>
                                ))}
                            </TableRow>
                        </TableFooter>
                    )}
                </Table>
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
