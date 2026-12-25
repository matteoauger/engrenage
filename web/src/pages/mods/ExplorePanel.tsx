import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faPuzzlePiece } from '@fortawesome/free-solid-svg-icons'

import type { StagedMod } from '../../api/types'
import { Button } from '../../components/ui/Button'
import { SelectField } from '../../components/ui/form/SelectField'
import { TextField } from '../../components/ui/form/TextField'
import { ModDetailsDialog } from './ModDetailsDialog'
import type { useModCatalog } from './useModCatalog'

interface ExplorePanelProps {
    catalog: ReturnType<typeof useModCatalog>
    staged: StagedMod[]
    gameVersion: string
    onAdd: (modDbId: number, releaseId: number) => void
    onUpdate: (modId: string, releaseId: number) => void
    adding: boolean
}

export function ExplorePanel({
    catalog,
    staged,
    gameVersion,
    onAdd,
    onUpdate,
    adding,
}: ExplorePanelProps) {
    const { t } = useTranslation()
    const {
        search,
        setSearch,
        submitSearch,
        submittedSearch,
        compatibleOnly,
        setCompatibleOnly,
        catalogSort,
        setCatalogSort,
        selected,
        setSelected,
        catalogQuery,
        detailQuery,
        items,
    } = catalog
    const supported = catalogQuery.data?.pages[0]?.versionSupported ?? true
    const alreadyAdded = new Set(staged.map((mod) => mod.modDbId))
    const selectedMod = staged.find((mod) => mod.modDbId === selected)
    return (
        <div className="space-y-5">
            <form
                className="flex max-w-xl items-end gap-2"
                onSubmit={(event) => {
                    event.preventDefault()
                    submitSearch()
                }}
            >
                <TextField
                    type="search"
                    label={t('mods.searchLabel')}
                    placeholder={t('mods.searchPlaceholder')}
                    wrapperClassName="min-w-0 flex-1"
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                />
                <Button type="submit" variant="primary" className="shrink-0">
                    {t('mods.search')}
                </Button>
            </form>
            <div className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
                <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-text-muted">
                    <input
                        type="checkbox"
                        checked={compatibleOnly}
                        onChange={(event) =>
                            setCompatibleOnly(event.target.checked)
                        }
                        className="size-4 accent-accent"
                    />
                    {t('mods.compatibleOnly')}
                </label>
                {!submittedSearch && (
                    <SelectField
                        label={t('mods.sortBy')}
                        value={catalogSort}
                        options={[
                            {
                                value: 'recent',
                                label: t('mods.sortRecent'),
                            },
                            {
                                value: 'downloads',
                                label: t('mods.sortDownloads'),
                            },
                        ]}
                        onChange={(event) =>
                            setCatalogSort(
                                event.target.value as typeof catalogSort
                            )
                        }
                        wrapperClassName="w-full sm:w-56"
                    />
                )}
            </div>
            {!supported && (
                <div className="rounded-lg border border-warning/40 bg-warning/5 px-4 py-5 text-sm text-warning">
                    {t('mods.noVersionTag')}
                </div>
            )}
            {!supported && compatibleOnly ? null : catalogQuery.isError &&
              items.length === 0 ? (
                <div className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.catalogFailed')}
                </div>
            ) : catalogQuery.isPending ? (
                <div
                    role="status"
                    className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted"
                >
                    {t('mods.searching')}
                </div>
            ) : items.length === 0 && !catalogQuery.hasNextPage ? (
                <div className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.noResults')}
                </div>
            ) : items.length === 0 ? (
                <p className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                    {t('mods.moreAvailable')}
                </p>
            ) : (
                <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                    {items.map((mod) => (
                        <li
                            key={mod.modDbId}
                            className="group flex min-h-40 flex-col rounded-xl border bg-surface p-4 transition-[border-color,box-shadow,transform] hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-md"
                        >
                            <div className="flex items-start gap-3">
                                {mod.thumbnail ? (
                                    <img
                                        src={mod.thumbnail}
                                        alt=""
                                        className="size-11 shrink-0 rounded-lg border bg-surface-raised object-cover"
                                        loading="lazy"
                                    />
                                ) : (
                                    <div className="grid size-11 shrink-0 place-items-center rounded-lg border bg-surface-raised text-text-muted">
                                        <FontAwesomeIcon
                                            icon={faPuzzlePiece}
                                            aria-hidden="true"
                                        />
                                    </div>
                                )}
                                <div className="min-w-0">
                                    <Button
                                        type="button"
                                        variant="link"
                                        size="sm"
                                        className="justify-start px-0 py-0 text-left text-sm font-semibold leading-snug"
                                        onClick={() => setSelected(mod.modDbId)}
                                    >
                                        {mod.name}
                                    </Button>
                                    <p className="mt-1 text-xs text-text-muted">
                                        {mod.selectedRelease
                                            ? t('mods.releaseVersion', {
                                                  version:
                                                      mod.selectedRelease
                                                          .version,
                                              })
                                            : t('mods.noCompatibleRelease')}
                                    </p>
                                </div>
                            </div>
                            <p className="mt-3 line-clamp-3 flex-1 text-sm leading-relaxed text-text-muted">
                                {mod.summary || t('mods.noSummary')}
                            </p>
                            <div className="mt-4 flex items-center justify-between gap-3 border-t pt-3">
                                <Button
                                    type="button"
                                    variant="link"
                                    size="sm"
                                    className="justify-start px-0 py-0 text-xs"
                                    onClick={() => setSelected(mod.modDbId)}
                                >
                                    {t('mods.details')}
                                </Button>
                                {alreadyAdded.has(mod.modDbId) ? (
                                    <span className="rounded-full bg-success/10 px-2.5 py-1 text-xs font-medium text-success">
                                        {t('mods.added')}
                                    </span>
                                ) : (
                                    <Button
                                        size="sm"
                                        variant="primary"
                                        disabled={
                                            !mod.selectedRelease || adding
                                        }
                                        onClick={() =>
                                            mod.selectedRelease &&
                                            onAdd(
                                                mod.modDbId,
                                                mod.selectedRelease.releaseId
                                            )
                                        }
                                    >
                                        {t('mods.add')}
                                    </Button>
                                )}
                            </div>
                        </li>
                    ))}
                </ul>
            )}
            {catalogQuery.isError && items.length > 0 && (
                <p role="alert" className="text-sm text-danger">
                    {t('mods.catalogFailed')}
                </p>
            )}
            {catalogQuery.hasNextPage && !catalogQuery.isPending && (
                <div className="flex justify-center">
                    <Button
                        variant="secondary"
                        disabled={catalogQuery.isFetchingNextPage}
                        onClick={() => void catalogQuery.fetchNextPage()}
                    >
                        {catalogQuery.isFetchingNextPage
                            ? t('mods.searching')
                            : t('mods.loadMore')}
                    </Button>
                </div>
            )}
            <ModDetailsDialog
                detail={detailQuery.data}
                selectedMod={selectedMod}
                selected={selected !== null}
                gameVersion={gameVersion}
                loading={detailQuery.isPending}
                failed={detailQuery.isError}
                adding={adding}
                onRetry={() => void detailQuery.refetch()}
                onClose={() => setSelected(null)}
                onAdd={onAdd}
                onUpdate={onUpdate}
            />
        </div>
    )
}
