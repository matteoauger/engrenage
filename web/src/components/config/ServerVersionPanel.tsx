import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faCircleArrowUp } from '@fortawesome/free-solid-svg-icons'

import { apiGet, apiPost, apiPut } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { AssignedVersionResponse, VersionsResponse } from '../../api/types'
import { localizeKnownApiError } from '../../api/errors'
import { compareVersionNames } from '../../lib/version'
import type { Channel } from '../../lib/channels'
import { ConfirmDialog } from '../ConfirmDialog'
import { useToast } from '../toast'
import { ChannelSelect } from './ChannelSelect'
import { VersionSelect } from './VersionSelect'
import { Panel } from '../ui/Panel'

/**
 * Server version management: pick a channel and a version, download it
 * (the backend extracts the tarball into the runner folder as part of the
 * download) and assign it to the server. Assigning is a pure switch: the
 * backend refuses versions whose runner folder is not on disk, so Save is
 * disabled until `install.folderPresent` — mirroring the 409 it would
 * return. Extraction runs when the download completes; the panel reports
 * the install lifecycle next to the download one.
 *
 * The download button stays usable for already-downloaded versions
 * (labelled "Re-download"): it is the retry path for a failed download
 * or extraction. Save waits out any download/extraction of the selected
 * version before it can switch.
 *
 * Selection state: the assigned version is the default choice (derived
 * during render); the two override states only exist once the user picks
 * something explicitly. Channel and version stay linked: changing the
 * channel preselects that channel's newest version.
 */
export function ServerVersionPanel() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()

    const [channelOverride, setChannelOverride] = useState<Channel | null>(null)
    const [versionOverride, setVersionOverride] = useState<string | null>(null)
    const [confirmDowngrade, setConfirmDowngrade] = useState(false)
    const [savePending, setSavePending] = useState(false)
    const [downloadPending, setDownloadPending] = useState(false)

    const assignedQuery = useQuery({
        queryKey: ['server-version'],
        queryFn: () =>
            apiGet<AssignedVersionResponse>(endpoints.server.assignedVersion),
    })

    const assigned = assignedQuery.data?.version ?? null

    const versionsQuery = useQuery({
        queryKey: ['versions'],
        queryFn: () => apiGet<VersionsResponse>(endpoints.versions.list),
        // While any download or install is in flight, keep progress fresh:
        // the version panel shows both and housekeeping refuses in-flight
        // deletions.
        refetchInterval: (query) =>
            query.state.data?.versions.some(
                (version) =>
                    version.download?.state === 'queued' ||
                    version.download?.state === 'running' ||
                    version.install?.state === 'queued' ||
                    version.install?.state === 'running'
            )
                ? 1000
                : false,
    })

    const versions = versionsQuery.data?.versions ?? []
    const assignedRow = assigned
        ? versions.find((version) => version.name === assigned)
        : undefined

    const channel =
        channelOverride ??
        (assignedRow?.channel as Channel | undefined) ??
        'stable'
    // Effective selection, newest-first: an explicit user choice, else the
    // assigned version, else the channel's newest version (which is what a
    // native select displays anyway — the state must agree with it).
    const newestInChannel =
        versions.find((version) => version.channel === channel)?.name ?? null
    const selectedVersion = versionOverride ?? assigned ?? newestInChannel
    const channelVersions = versions.filter(
        (version) => version.channel === channel
    )
    const selected = versions.find(
        (version) => version.name === selectedVersion
    )
    const download = selected?.download
    const install = selected?.install
    const isDownloading =
        download?.state === 'queued' || download?.state === 'running'
    // The tarball is consumed right after extraction, so "already
    // downloaded" means any lifecycle row exists — not `filePresent`.
    const alreadyDownloaded = download !== undefined || install !== undefined
    const isInstalled = install?.folderPresent === true
    const isExtracting =
        install?.state === 'queued' || install?.state === 'running'

    const versionDiff =
        assigned && selectedVersion
            ? compareVersionNames(selectedVersion, assigned)
            : 0
    const isDowngrade = versionDiff !== null && versionDiff < 0

    // Update-available hint: the assigned version's own channel has a newer
    // release (icon only, next to the version label).
    const newestInAssignedChannel = assignedRow
        ? (versions.find((version) => version.channel === assignedRow.channel)
              ?.name ?? null)
        : null
    const updateAvailable =
        assignedRow !== undefined &&
        newestInAssignedChannel !== null &&
        (compareVersionNames(newestInAssignedChannel, assignedRow.name) ?? 0) >
            0

    // Toast when a download of the selected version transitions from
    // in-flight to a terminal state. A ref supplies the transition edge;
    // reloads mid-download start from a clean slate (no toast).
    const lastDownloadState = useRef<string | null>(null)
    useEffect(() => {
        const state = download?.state ?? null
        if (state === lastDownloadState.current) return
        const previous = lastDownloadState.current
        lastDownloadState.current = state

        const wasInFlight = previous === 'queued' || previous === 'running'
        if (wasInFlight && state === 'done') {
            push({
                variant: 'success',
                title: t('config.downloadSuccessToast', {
                    version: selectedVersion ?? '',
                }),
            })
        } else if (wasInFlight && state === 'failed') {
            // No detail: the backend error chain is English-only and must
            // not be rendered untranslated (same policy as error.rs).
            push({
                variant: 'error',
                title: t('config.downloadErrorToast', {
                    version: selectedVersion ?? '',
                }),
            })
        }
    }, [download, selectedVersion, push, t])

    // Same transition pattern for the install (extraction) lifecycle.
    const lastInstallState = useRef<string | null>(null)
    useEffect(() => {
        const state = install?.state ?? null
        if (state === lastInstallState.current) return
        const previous = lastInstallState.current
        lastInstallState.current = state

        const wasInFlight = previous === 'queued' || previous === 'running'
        if (wasInFlight && state === 'done') {
            push({
                variant: 'success',
                title: t('config.extractSuccessToast', {
                    version: selectedVersion ?? '',
                }),
            })
        } else if (wasInFlight && state === 'failed') {
            push({
                variant: 'error',
                title: t('config.extractErrorToast', {
                    version: selectedVersion ?? '',
                }),
            })
        }
    }, [install, selectedVersion, push, t])

    function onChannelChange(next: Channel) {
        setChannelOverride(next)
        // Link the version dropdown to the channel: preselect its newest
        // version (the API returns versions newest-first).
        const newest = versions.find((version) => version.channel === next)
        setVersionOverride(newest?.name ?? null)
    }

    async function startDownload() {
        if (!selectedVersion) return
        setDownloadPending(true)
        try {
            await apiPost(endpoints.versions.download(selectedVersion), {})
            // The download row is inserted synchronously server-side; a
            // refetch picks it up so the button locks on `queued` at once.
            await queryClient.invalidateQueries({ queryKey: ['versions'] })
        } catch (err) {
            push({
                variant: 'error',
                title: t('config.downloadErrorToast', {
                    version: selectedVersion,
                }),
                detail: localizeKnownApiError(t, err),
            })
        } finally {
            setDownloadPending(false)
        }
    }

    function save() {
        if (!selectedVersion) return
        if (isDowngrade) {
            setConfirmDowngrade(true)
            return
        }
        void assign()
    }

    /**
     * Cancel the downgrade dialog: close it and drop every explicit
     * selection, collapsing the panel back to its initial state — the
     * assigned version's channel + version when one is assigned, else the
     * Stable channel and its newest version (the derived defaults).
     */
    function cancelDialog() {
        setConfirmDowngrade(false)
        setChannelOverride(null)
        setVersionOverride(null)
    }

    async function assign() {
        if (!selectedVersion) return
        // Both dialog paths (confirm and the direct save) must close it.
        setConfirmDowngrade(false)
        setSavePending(true)
        try {
            await apiPut(endpoints.server.assignedVersion, {
                version: selectedVersion,
            })
            push({
                variant: 'success',
                title: t('config.saveSuccessToast', {
                    version: selectedVersion,
                }),
            })
            await queryClient.invalidateQueries({
                queryKey: ['server-version'],
            })
            await queryClient.invalidateQueries({ queryKey: ['versions'] })
        } catch (err) {
            push({
                variant: 'error',
                title: t('config.saveErrorToast'),
                detail: localizeKnownApiError(t, err),
            })
        } finally {
            setSavePending(false)
        }
    }

    const downloadDisabled =
        !selectedVersion || isDownloading || isExtracting || downloadPending

    // Save waits out any download/extraction of the selected version:
    // assigning mid-job would race the runner folder into place.
    const saveDisabled =
        !selectedVersion ||
        !isInstalled ||
        selectedVersion === assigned ||
        isDownloading ||
        isExtracting ||
        savePending

    return (
        <Panel
            title={t('config.serverVersionTitle')}
            description={
                assigned
                    ? t('config.assignedHint', { version: assigned })
                    : t('config.noAssignedHint')
            }
            actions={[
                {
                    label: alreadyDownloaded
                        ? t('config.redownloadButton')
                        : t('config.downloadButton'),
                    onClick: startDownload,
                    variant: 'secondary',
                    disabled: downloadDisabled,
                    className: 'disabled:hover:bg-transparent',
                },
                {
                    label: t('config.saveButton'),
                    onClick: save,
                    variant: 'primary',
                    disabled: saveDisabled,
                },
            ]}
        >
            {channel !== 'stable' && (
                <div
                    role="alert"
                    className="rounded-md border border-warning/40 bg-warning/10 px-3 py-2 text-sm text-warning"
                >
                    {t('config.experimentalWarning')}
                </div>
            )}

            <div className="mt-4 w-full flex flex-col gap-4">
                <div className="flex flex-col gap-1">
                    <span id="channel-label" className="text-sm font-medium">
                        {t('config.channelLabel')}
                    </span>
                    <ChannelSelect
                        value={channel}
                        onChange={onChannelChange}
                        ariaLabel={t('config.channelLabel')}
                    />
                </div>

                <div className="flex flex-col gap-1">
                    <span className="flex items-center gap-1.5 text-sm font-medium">
                        {t('config.versionLabel')}
                        {updateAvailable && (
                            <span
                                role="img"
                                aria-label={t('config.updateAvailable')}
                                title={t('config.updateAvailable')}
                            >
                                <FontAwesomeIcon
                                    icon={faCircleArrowUp}
                                    className="size-3.5 text-accent"
                                    aria-hidden="true"
                                />
                            </span>
                        )}
                    </span>
                    <VersionSelect
                        value={selectedVersion}
                        versions={channelVersions}
                        onChange={setVersionOverride}
                        ariaLabel={t('config.versionLabel')}
                    />
                </div>
            </div>

            {isDownloading && (
                <p className="mt-3 text-sm text-text-muted">
                    {download?.state === 'queued'
                        ? t('config.downloadingQueued')
                        : t('config.downloadingProgress', {
                              mib: ((download?.bytes ?? 0) / 1048576).toFixed(
                                  1
                              ),
                          })}
                </p>
            )}

            {isExtracting && (
                <p className="mt-3 text-sm text-text-muted">
                    {install?.state === 'queued'
                        ? t('config.extractingQueued')
                        : t('config.extracting')}
                </p>
            )}

            <ConfirmDialog
                open={confirmDowngrade}
                tone="danger"
                title={t('downgrade.title')}
                body={t('downgrade.body', {
                    current: assigned,
                    selected: selectedVersion,
                })}
                confirmLabel={t('downgrade.confirm')}
                cancelLabel={t('common.cancel')}
                onConfirm={assign}
                onCancel={cancelDialog}
            />
        </Panel>
    )
}
