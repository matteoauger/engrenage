import { useTranslation } from 'react-i18next'

import type { VersionInfo } from '../../api/types'
import { Chip, type ChipTone } from '../ui/Chip'
import { SelectListbox } from '../ui/SelectListbox'

/**
 * Download/install lifecycle chip: amber while a job is in flight, red on
 * failure, green "Downloaded" once the runner folder is on disk (the
 * tarball is consumed right after extraction, so the folder is the normal
 * downloaded state), gray otherwise.
 */
function VersionChip({ version }: { version: VersionInfo }) {
    const { t } = useTranslation()
    const downloading =
        version.download?.state === 'queued' ||
        version.download?.state === 'running'
    const extracting =
        version.install?.state === 'queued' ||
        version.install?.state === 'running'
    const failed =
        version.download?.state === 'failed' ||
        version.install?.state === 'failed'

    let tone: ChipTone
    let label: string
    if (downloading) {
        tone = 'warning'
        label = t('config.badgeDownloading')
    } else if (extracting) {
        tone = 'warning'
        label = t('config.badgeExtracting')
    } else if (failed) {
        tone = 'danger'
        label = t('config.badgeFailed')
    } else if (version.install?.folderPresent) {
        tone = 'success'
        label = t('config.badgeDownloaded')
    } else {
        tone = 'neutral'
        label = t('config.badgeNotDownloaded')
    }

    return <Chip tone={tone}>{label}</Chip>
}

function VersionRow({ version }: { version: VersionInfo }) {
    return (
        <span className="flex w-full min-w-0 items-center justify-between gap-2">
            <span className="truncate">{version.name}</span>
            <VersionChip version={version} />
        </span>
    )
}

/** Version picker, matching the channel dropdown: custom listbox (native
 *  options cannot carry the colored chip). Options show the version name
 *  plus its lifecycle chip; the selected row gets a checkmark from the
 *  shared listbox. Without any versions in the channel, a disabled trigger
 *  explains why (the listbox needs at least one option to navigate). */
export function VersionSelect({
    value,
    versions,
    onChange,
    ariaLabel,
}: {
    value: string | null
    versions: VersionInfo[]
    onChange: (version: string) => void
    ariaLabel: string
}) {
    const { t } = useTranslation()
    const triggerClassName =
        'flex w-full items-center gap-2 rounded-md border bg-bg px-3 py-2 text-sm outline-none hover:bg-surface-hover focus:border-accent'
    const listClassName =
        'absolute z-20 mt-1 max-h-60 w-full overflow-y-auto rounded-md border bg-surface py-1 shadow-md'

    if (versions.length === 0) {
        return (
            <button
                type="button"
                disabled
                aria-label={ariaLabel}
                className={`${triggerClassName} cursor-not-allowed opacity-60`}
            >
                {t('config.noVersions')}
            </button>
        )
    }

    return (
        <SelectListbox
            id="version-select"
            ariaLabel={ariaLabel}
            value={value ?? ''}
            options={versions.map((version) => ({
                value: version.name,
                content: <VersionRow version={version} />,
            }))}
            onChange={onChange}
            triggerClassName={triggerClassName}
            listClassName={listClassName}
        />
    )
}
