import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { apiGet, apiPatch, apiPost } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import { localizeKnownApiError } from '../../api/errors'
import type { ServerStatusResponse, SettingsResponse } from '../../api/types'
import { parsePort } from '../../lib/port'
import { ConfirmDialog } from '../ConfirmDialog'
import { useToast } from '../toast'
import { NumberField } from '../ui/form/NumberField'
import { Panel } from '../ui/Panel'
import { ToggleField } from '../ui/form/ToggleField'

/**
 * Server settings panel: the dashboard-editable subset of the manager
 * configuration, persisted through `PATCH /api/settings` into the TOML
 * file (the backend owns validation and the atomic write).
 *
 * - Autostart toggle saves immediately: optimistic cache update, rollback
 *   plus error toast on failure — the switch state is the confirmation.
 * - Port is an explicit edit + Save flow. The backend exposes the port
 *   only once it has grown support (`serverPort` in the GET response);
 *   until then the field renders inert with a hint. Saving while the
 *   gameserver is running offers a restart (confirm dialog), since the
 *   new port only takes effect on a fresh process.
 */
export function ServerSettingsPanel() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()

    const settingsQuery = useQuery({
        queryKey: ['settings'],
        queryFn: () => apiGet<SettingsResponse>(endpoints.settings),
    })
    // Shared key with the dashboard's status card: one cache entry feeds
    // both, and the settings panel does not duplicate polling config.
    const statusQuery = useQuery({
        queryKey: ['server-status'],
        queryFn: () => apiGet<ServerStatusResponse>(endpoints.server.status),
        refetchInterval: 3000,
    })

    const settings = settingsQuery.data
    const portSupported = settings?.serverPort !== undefined

    const [portDraft, setPortDraft] = useState<string>('')
    const [savePending, setSavePending] = useState(false)
    const [restartPending, setRestartPending] = useState(false)
    const [confirmRestart, setConfirmRestart] = useState(false)

    // Seed the draft once the backend reports the current port. The ref
    // supplies the seeding edge so refetches never clobber the user's
    // in-progress edit.
    const seededRef = useRef(false)
    useEffect(() => {
        if (!seededRef.current && settings?.serverPort !== undefined) {
            seededRef.current = true
            setPortDraft(String(settings.serverPort))
        }
    }, [settings?.serverPort])

    const autostartMutation = useMutation({
        mutationFn: (checked: boolean) =>
            apiPatch<SettingsResponse>(endpoints.settings, {
                autostartGameserver: checked,
            }),
        onMutate: async (checked) => {
            await queryClient.cancelQueries({ queryKey: ['settings'] })
            const previous = queryClient.getQueryData<SettingsResponse>([
                'settings',
            ])
            queryClient.setQueryData<SettingsResponse>(['settings'], (old) =>
                old ? { ...old, autostartGameserver: checked } : old
            )
            return { previous }
        },
        onError: (err, _checked, context) => {
            if (context) {
                queryClient.setQueryData(['settings'], context.previous)
            }
            push({
                variant: 'error',
                title: t('serverSettings.autostart.saveErrorToast'),
                detail: localizeKnownApiError(t, err),
            })
        },
        onSettled: () => {
            void queryClient.invalidateQueries({ queryKey: ['settings'] })
        },
    })

    const parsedPort = parsePort(portDraft)
    const invalidPort = portDraft.trim() !== '' && parsedPort === null
    const portChanged =
        portSupported &&
        parsedPort !== null &&
        parsedPort !== settings?.serverPort
    const savePortDisabled =
        !portSupported ||
        !portChanged ||
        invalidPort ||
        savePending ||
        restartPending

    async function savePort() {
        if (savePortDisabled || settings === undefined) return
        const port = parsedPort
        setSavePending(true)
        try {
            await apiPatch<SettingsResponse>(endpoints.settings, {
                autostartGameserver: settings.autostartGameserver,
                serverPort: port,
            })
            push({
                variant: 'success',
                title: t('serverSettings.port.saveSuccessToast'),
            })
            await queryClient.invalidateQueries({ queryKey: ['settings'] })
            // A running gameserver still listens on the old port: offer
            // the restart instead of leaving the change silently latent.
            if (statusQuery.data?.state === 'running') {
                setConfirmRestart(true)
            }
        } catch (err) {
            push({
                variant: 'error',
                title: t('serverSettings.port.saveErrorToast'),
                detail: localizeKnownApiError(t, err),
            })
        } finally {
            setSavePending(false)
        }
    }

    async function restartServer() {
        setConfirmRestart(false)
        setRestartPending(true)
        try {
            await apiPost<ServerStatusResponse>(
                endpoints.server.restart,
                undefined
            )
            push({
                variant: 'info',
                title: t('serverSettings.restartToast'),
            })
            await queryClient.invalidateQueries({ queryKey: ['server-status'] })
        } catch (err) {
            push({
                variant: 'error',
                title: t('dashboard.serverActionErrorToast'),
                detail: localizeKnownApiError(t, err),
            })
        } finally {
            setRestartPending(false)
        }
    }

    return (
        <Panel
            title={t('serverSettings.title')}
            description={t('serverSettings.hint')}
            actions={[
                {
                    label: t('config.saveButton'),
                    onClick: savePort,
                    variant: 'primary',
                    disabled: savePortDisabled,
                },
            ]}
        >
            <div className="flex flex-col gap-4">
                <ToggleField
                    label={t('serverSettings.autostart.label')}
                    description={t('serverSettings.autostart.description')}
                    checked={settings?.autostartGameserver ?? false}
                    onChange={(checked) => autostartMutation.mutate(checked)}
                    disabled={settingsQuery.isPending}
                    saving={autostartMutation.isPending}
                />

                <NumberField
                    label={t('serverSettings.port.label')}
                    description={t('serverSettings.port.description')}
                    value={portDraft}
                    onChange={(e) => setPortDraft(e.target.value)}
                    min={1}
                    max={65535}
                    step={1}
                    inputMode="numeric"
                    disabled={!portSupported || savePending || restartPending}
                    invalid={invalidPort}
                    error={
                        invalidPort
                            ? t('serverSettings.port.invalid')
                            : undefined
                    }
                    inline="sm"
                    className="sm:w-[150px]"
                />
            </div>

            <ConfirmDialog
                open={confirmRestart}
                title={t('dashboard.serverConfirmRestartTitle')}
                body={t('dashboard.serverConfirmRestartBody')}
                confirmLabel={t('dashboard.serverRestart')}
                cancelLabel={t('common.cancel')}
                onConfirm={() => void restartServer()}
                onCancel={() => setConfirmRestart(false)}
            />
        </Panel>
    )
}
