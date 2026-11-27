import type { FormEvent, ReactNode } from 'react'

import { cn } from '../../../lib/cn'

/**
 * The app's `<form>` element: preventDefault plus submit handling, and a
 * `pending` guard so a second Enter cannot double-submit while the
 * handler is in flight. Callers own the field state and render their
 * error with `Alert` between the fields and the submit button; the
 * submit `Button` is wired to `disabled={pending}` by the caller.
 */
export function Form({
    onSubmit,
    pending = false,
    className,
    children,
}: {
    onSubmit: () => void | Promise<void>
    pending?: boolean
    className?: string
    children: ReactNode
}) {
    function handleSubmit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault()
        if (pending) return
        void onSubmit()
    }

    return (
        <form
            onSubmit={handleSubmit}
            className={cn('flex flex-col gap-4', className)}
        >
            {children}
        </form>
    )
}
