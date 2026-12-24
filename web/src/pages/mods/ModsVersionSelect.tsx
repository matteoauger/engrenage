import { useTranslation } from 'react-i18next'

import type { VersionInfo } from '../../api/types'
import { Chip } from '../../components/ui/Chip'
import { SelectListbox } from '../../components/ui/SelectListbox'

export function ModsVersionSelect({
    value,
    versions,
    assigned,
    onChange,
}: {
    value: string
    versions: VersionInfo[]
    assigned: string | null
    onChange: (version: string) => void
}) {
    const { t } = useTranslation()
    const label = t('mods.gameVersion')
    return (
        <div className="w-full space-y-1 sm:max-w-xs">
            <span className="text-sm font-medium">{label}</span>
            <SelectListbox
                id="mods-version-select"
                ariaLabel={label}
                value={value}
                options={versions.map((row) => ({
                    value: row.name,
                    content: (
                        <span className="flex min-w-0 flex-1 items-center justify-between gap-2">
                            <span className="truncate">{row.name}</span>
                            {row.name === assigned && (
                                <Chip tone="success">{t('mods.current')}</Chip>
                            )}
                        </span>
                    ),
                }))}
                onChange={onChange}
                triggerClassName="flex w-full items-center gap-2 rounded-md border bg-bg px-3 py-2 text-sm outline-none hover:bg-surface-hover focus:border-accent"
                listClassName="absolute z-20 mt-1 max-h-60 w-full overflow-y-auto rounded-md border bg-surface py-1 shadow-md"
            />
        </div>
    )
}
