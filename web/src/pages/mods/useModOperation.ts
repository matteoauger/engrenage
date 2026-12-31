import { useEffect, useRef, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiGet } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { ModOperation } from '../../api/types'
import { useToast } from '../../components/toast'

type OperationKind = 'add' | 'update' | 'import' | 'upload'

export function useModOperation() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()
    const notifiedJob = useRef<string | null>(null)
    const [active, setActive] = useState<{
        job: ModOperation
        kind: OperationKind
    } | null>(null)
    const operationQuery = useQuery({
        queryKey: ['mods', 'operation', active?.job.id],
        queryFn: () =>
            apiGet<ModOperation>(endpoints.mods.operation(active!.job.id)),
        enabled:
            !!active &&
            (active.job.state === 'queued' || active.job.state === 'running'),
        refetchInterval: (query) => {
            const state = query.state.data?.state
            return state === 'queued' || state === 'running' ? 1000 : false
        },
    })
    const currentOperation = operationQuery.data ?? active?.job ?? null
    const operationKind = active?.kind ?? 'add'

    useEffect(() => {
        const finished = currentOperation
        if (finished?.state !== 'done' && finished?.state !== 'failed') return
        if (notifiedJob.current !== finished.id) {
            notifiedJob.current = finished.id
            if (operationKind === 'add') {
                push({
                    variant: finished.state === 'done' ? 'success' : 'error',
                    title: t(
                        finished.state === 'done'
                            ? 'mods.added'
                            : 'mods.actionFailed'
                    ),
                    ...(finished.state === 'failed' && {
                        detail: t(
                            `mods.operationErrors.${finished.error ?? 'unknown'}`
                        ),
                    }),
                })
            }
            if (finished.state === 'done') {
                void queryClient.invalidateQueries({
                    queryKey: ['mods', 'manifest', finished.gameVersion],
                })
            }
        }
    }, [currentOperation, operationKind, push, queryClient, t])

    return {
        currentOperation,
        operationKind,
        operationBytes:
            operationQuery.data?.bytes ?? currentOperation?.bytes ?? 0,
        startOperation: (job: ModOperation, kind: OperationKind) =>
            setActive({ job, kind }),
        clearOperation: () => setActive(null),
    }
}
