import { useTranslation } from 'react-i18next'

import { ConfirmDialog } from '../../components/ui/ConfirmDialog'

export type PendingConfirmation =
    | { kind: 'remove'; modId: string; dependents: string[] }
    | {
          kind: 'update-all'
          entries: { modId: string; releaseId: number }[]
      }
    | { kind: 'unconfirmed'; modDbId: number; releaseId: number }

export function ModsConfirmation({
    pending,
    onCancel,
    onConfirm,
}: {
    pending: PendingConfirmation | null
    onCancel: () => void
    onConfirm: (pending: PendingConfirmation) => void
}) {
    const { t } = useTranslation()
    const removing = pending?.kind === 'remove'
    const title =
        pending?.kind === 'unconfirmed'
            ? t('mods.unconfirmedTitle')
            : removing
              ? t('mods.remove')
              : t('mods.updateAll', { count: pending?.entries.length ?? 0 })

    return (
        <ConfirmDialog
            open={pending !== null}
            title={title}
            body={
                pending?.kind === 'unconfirmed'
                    ? t('mods.unconfirmedBody')
                    : removing
                      ? t('mods.confirmDependentRemoval', {
                            names: pending.dependents.join(', '),
                        })
                      : t('mods.confirmUpdateAll', {
                            count: pending?.entries.length ?? 0,
                        })
            }
            confirmLabel={title}
            cancelLabel={t('common.cancel')}
            tone={removing ? 'danger' : 'default'}
            onCancel={onCancel}
            onConfirm={() => {
                if (pending) onConfirm(pending)
            }}
        />
    )
}
