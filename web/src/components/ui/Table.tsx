import type { ComponentPropsWithoutRef } from 'react'

import { cn } from '../../lib/cn'

export function Table({
    className,
    ...props
}: ComponentPropsWithoutRef<'table'>) {
    return <table className={cn('w-full text-sm', className)} {...props} />
}

export function TableHeader({
    className,
    ...props
}: ComponentPropsWithoutRef<'thead'>) {
    return (
        <thead
            className={cn(
                'border-b text-left text-xs text-text-muted',
                className
            )}
            {...props}
        />
    )
}

export function TableBody({
    className,
    ...props
}: ComponentPropsWithoutRef<'tbody'>) {
    return <tbody className={className} {...props} />
}

export function TableFooter({
    className,
    ...props
}: ComponentPropsWithoutRef<'tfoot'>) {
    return (
        <tfoot
            className={cn('border-t text-xs text-text-muted', className)}
            {...props}
        />
    )
}

export function TableRow({
    className,
    ...props
}: ComponentPropsWithoutRef<'tr'>) {
    return (
        <tr className={cn('border-b border-border/60', className)} {...props} />
    )
}

export function TableHead({
    className,
    ...props
}: ComponentPropsWithoutRef<'th'>) {
    return <th className={cn('px-3 py-2 font-medium', className)} {...props} />
}

export function TableCell({
    className,
    ...props
}: ComponentPropsWithoutRef<'td'>) {
    return <td className={cn('px-3 py-2', className)} {...props} />
}
