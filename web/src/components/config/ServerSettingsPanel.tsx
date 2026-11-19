import { useLayoutEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery, useQueryClient } from '@tanstack/react-query'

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
 * Every field is a local draft and one Save button applies them
 * together. The drafts are seeded once from the loaded settings;
 * refetches never clobber an in-progress edit. A failed save keeps the
 * drafts so the user can fix and retry. Saving a *changed* port while
 * the gameserver is running offers a restart (confirm dialog), since
 * the new port only takes effect on a fresh process; an autostart-only
 * save never does.
 */
export function ServerSettingsPanel() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()

    const settingsQuery = useQuery({
        queryKey: ['settings'],
        queryFn: () => apiGet<SettingsResponse>(endpoints.settings),
    })

    const settings = settingsQuery.data

    const [autostartDraft, setAutostartDraft] = useState<boolean | null>(null)
    const [portDraft, setPortDraft] = useState<string>('')
    const [savePending, setSavePending] = useState(false)
    const [restartPending, setRestartPending] = useState(false)
    const [confirmRestart, setConfirmRestart] = useState(false)

    // Seed both drafts once the settings arrive. The ref supplies the
    // seeding edge so refetches never clobber the user's in-progress
    // edits. A layout effect runs before the browser paints, so a cached
    // query seeds the drafts before the first frame and the toggle never
    // renders an intermediate value (which would animate as a blink).
    const seededRef = useRef(false)
    useLayoutEffect(() => {
        if (!seededRef.current && settings) {
            seededRef.current = true
            setAutostartDraft(settings.autostartGameserver)
            setPortDraft(String(settings.serverPort))
        }
    }, [settings])

    const parsedPort = parsePort(portDraft)
    const invalidPort = portDraft.trim() !== '' && parsedPort === null
    const portChanged =
        parsedPort !== null && parsedPort !== settings?.serverPort
    const autostartChanged =
        autostartDraft !== null &&
        autostartDraft !== settings?.autostartGameserver
    const saveDisabled =
        !(autostartChanged || portChanged) ||
        invalidPort ||
        savePending ||
        restartPending

    async function saveSettings() {
        if (saveDisabled || settings === undefined || autostartDraft === null) {
            return
        }
        const autostart = autostartDraft
        const port = parsedPort
        const portDidChange = portChanged
        setSavePending(true)
        try {
            // The port is only sent when it actually changed: the
            // backend treats an absent `serverPort` as "leave
            // unchanged", which also keeps the restart offer below
            // meaningful.
            await apiPatch<SettingsResponse>(endpoints.settings, {
                autostartGameserver: autostart,
                ...(portDidChange ? { serverPort: port } : {}),
            })
            push({
                variant: 'success',
                title: t('serverSettings.saveSuccessToast'),
            })
            await queryClient.invalidateQueries({ queryKey: ['settings'] })
            // A running gameserver still listens on the old port: offer
            // the restart instead of leaving the change silently latent.
            // The state is read fresh rather than from the polled status
            // cache: a failed or not-yet-arrived poll must not silently
            // skip the offer. A failed read here is not a save failure.
            if (portDidChange) {
                const status = await apiGet<ServerStatusResponse>(
                    endpoints.server.status
                ).catch(() => null)
                if (status?.state === 'running') {
                    setConfirmRestart(true)
                }
            }
        } catch (err) {
            push({
                variant: 'error',
                title: t('serverSettings.saveErrorToast'),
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
                    onClick: saveSettings,
                    variant: 'primary',
                    disabled: saveDisabled,
                },
            ]}
        >
            {/* The fields render only once the drafts are seeded: before
                that the toggle would briefly paint `false` and animate to
                the real value (a blink). The fields stay enabled during
                saves and restarts — drafts are the source of truth, and a
                disabling flicker reads as a glitch. */}
            {autostartDraft !== null && (
                <div className="flex flex-col gap-4">
                    <ToggleField
                        label={t('serverSettings.autostart.label')}
                        description={t('serverSettings.autostart.description')}
                        checked={autostartDraft}
                        onChange={setAutostartDraft}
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
            )}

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
