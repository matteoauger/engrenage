import { useLayoutEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery, useQueryClient } from '@tanstack/react-query'

import { apiGet, apiPatch, apiPost } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import { localizeKnownApiError } from '../../api/errors'
import type { ServerStatusResponse, SettingsResponse } from '../../api/types'
import { useStatusWsLink } from '../../hooks/statusWs'
import { parsePort } from '../../lib/port'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { useToast } from '../toast'
import { NumberField } from '../ui/form/NumberField'
import { SelectField } from '../ui/form/SelectField'
import { Panel } from '../ui/Panel'
import { ToggleField } from '../ui/form/ToggleField'
import { ConfigQueryState } from './ConfigQueryState'

const LOG_RETENTION_PRESETS = [1, 3, 6, 12, 24] as const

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
    // Callback-only link: the status is read inside `saveSettings` (and
    // only there), so the panel must not re-render on every WS frame.
    const statusLink = useStatusWsLink()

    const settingsQuery = useQuery({
        queryKey: ['settings'],
        queryFn: () => apiGet<SettingsResponse>(endpoints.settings),
    })

    const settings = settingsQuery.data

    const [autostartDraft, setAutostartDraft] = useState<boolean | null>(null)
    const [portDraft, setPortDraft] = useState<string>('')
    const [logRetentionDraft, setLogRetentionDraft] = useState<number | null>(
        null
    )
    const [savePending, setSavePending] = useState(false)
    const [restartPending, setRestartPending] = useState(false)
    const [confirmRestart, setConfirmRestart] = useState(false)

    // Seed drafts once the settings arrive. The ref supplies the
    // seeding edge so refetches never clobber the user's in-progress
    // edits. A layout effect runs before the browser paints, so a cached
    // query seeds the drafts before the first frame and controls never
    // render intermediate values.
    const seededRef = useRef(false)
    useLayoutEffect(() => {
        if (!seededRef.current && settings) {
            seededRef.current = true
            setAutostartDraft(settings.autostartGameserver)
            setPortDraft(String(settings.serverPort))
            setLogRetentionDraft(settings.logRetentionMonths)
        }
    }, [settings])

    const parsedPort = parsePort(portDraft)
    const invalidPort = portDraft.trim() !== '' && parsedPort === null
    const portChanged =
        parsedPort !== null && parsedPort !== settings?.serverPort
    const autostartChanged =
        autostartDraft !== null &&
        autostartDraft !== settings?.autostartGameserver
    const logRetentionChanged =
        logRetentionDraft !== null &&
        logRetentionDraft !== settings?.logRetentionMonths
    const saveDisabled =
        !(autostartChanged || portChanged || logRetentionChanged) ||
        invalidPort ||
        savePending ||
        restartPending

    async function saveSettings() {
        if (
            saveDisabled ||
            settings === undefined ||
            autostartDraft === null ||
            logRetentionDraft === null
        ) {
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
                ...(logRetentionChanged
                    ? { logRetentionMonths: logRetentionDraft }
                    : {}),
            })
            push({
                variant: 'success',
                title: t('serverSettings.saveSuccessToast'),
            })
            await queryClient.invalidateQueries({ queryKey: ['settings'] })
            // A running gameserver still listens on the old port: offer
            // the restart instead of leaving the change silently latent.
            // The state comes from the status WS stream (the only status
            // source); when the stream is down there is nothing reliable
            // to offer on, so the offer is skipped.
            if (
                portDidChange &&
                statusLink.snapshot().status?.state === 'running'
            ) {
                setConfirmRestart(true)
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

    if (!settings) {
        return (
            <Panel title={t('serverSettings.title')}>
                <ConfigQueryState
                    pending={settingsQuery.isPending}
                    error={settingsQuery.isError}
                    onRetry={() => void settingsQuery.refetch()}
                />
            </Panel>
        )
    }

    return (
        <Panel
            title={t('serverSettings.title')}
            actions={[
                {
                    label: t('config.saveButton'),
                    onClick: saveSettings,
                    variant: 'primary',
                    disabled: saveDisabled,
                },
            ]}
        >
            {/* The fields render only once their drafts are seeded. They stay
                enabled during saves and restarts — drafts are the source of
                truth, and a disabling flicker reads as a glitch. */}
            {autostartDraft !== null && logRetentionDraft !== null && (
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

                    <SelectField
                        label={t('serverSettings.logs.retentionLabel')}
                        description={t(
                            'serverSettings.logs.retentionDescription'
                        )}
                        value={String(logRetentionDraft)}
                        onChange={(event) =>
                            setLogRetentionDraft(Number(event.target.value))
                        }
                        options={[
                            ...(LOG_RETENTION_PRESETS.includes(
                                logRetentionDraft as (typeof LOG_RETENTION_PRESETS)[number]
                            )
                                ? []
                                : [
                                      {
                                          value: String(logRetentionDraft),
                                          label: t(
                                              'serverSettings.logs.currentRetentionOption',
                                              { months: logRetentionDraft }
                                          ),
                                      },
                                  ]),
                            ...LOG_RETENTION_PRESETS.map((months) => ({
                                value: String(months),
                                label: t(
                                    'serverSettings.logs.retentionOption',
                                    { count: months }
                                ),
                            })),
                        ]}
                    />
                </div>
            )}

            <ConfirmDialog
                open={confirmRestart}
                title={t('serverSettings.restart.title')}
                body={t('serverSettings.restart.body')}
                confirmLabel={t('serverSettings.restart.confirm')}
                cancelLabel={t('serverSettings.restart.later')}
                onConfirm={() => void restartServer()}
                onCancel={() => setConfirmRestart(false)}
            />
        </Panel>
    )
}
