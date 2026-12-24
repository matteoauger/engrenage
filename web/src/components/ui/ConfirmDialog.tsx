import { useRef, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'

import { Button } from './Button'
import { Dialog } from './Dialog'

/**
 * Confirmation-specific composition of the shared dialog primitive.
 */
export function ConfirmDialog({
    open,
    title,
    body,
    confirmLabel,
    cancelLabel,
    tone = 'default',
    confirmDisabled = false,
    children,
    onConfirm,
    onCancel,
}: {
    open: boolean
    title: string
    body: string
    confirmLabel: string
    cancelLabel: string
    children?: ReactNode
    confirmDisabled?: boolean
    /** `danger` renders the confirm button in the destructive color. */
    tone?: 'default' | 'danger'
    onConfirm: () => void
    onCancel: () => void
}) {
    const { t } = useTranslation()
    const cancelRef = useRef<HTMLButtonElement>(null)

    return (
        <Dialog
            open={open}
            title={title}
            description={body}
            closeLabel={t('common.close')}
            onClose={onCancel}
            initialFocusRef={cancelRef}
            size="sm"
        >
            {children && <div className="flex flex-col gap-3">{children}</div>}
            <div className="mt-6 flex justify-end gap-2">
                <Button ref={cancelRef} variant="secondary" onClick={onCancel}>
                    {cancelLabel}
                </Button>
                <Button
                    variant={tone === 'danger' ? 'danger' : 'primary'}
                    disabled={confirmDisabled}
                    onClick={onConfirm}
                >
                    {confirmLabel}
                </Button>
            </div>
        </Dialog>
    )
}
