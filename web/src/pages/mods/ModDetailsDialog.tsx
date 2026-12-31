import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faArrowUpRightFromSquare } from '@fortawesome/free-solid-svg-icons'

import type { ModDetail, StagedMod } from '../../api/types'
import { Button } from '../../components/ui/Button'
import { Dialog } from '../../components/ui/Dialog'
import { Title } from '../../components/ui/Title'

const RELEASES_PER_PAGE = 8

export function ModDetailsDialog({
    detail,
    selectedMod,
    selected,
    gameVersion,
    loading,
    failed,
    adding,
    onRetry,
    onClose,
    onAdd,
    onUpdate,
}: {
    detail?: ModDetail
    selectedMod?: StagedMod
    selected: boolean
    gameVersion: string
    loading: boolean
    failed: boolean
    adding: boolean
    onRetry: () => void
    onClose: () => void
    onAdd: (modDbId: number, releaseId: number, compatible: boolean) => void
    onUpdate: (modId: string, releaseId: number) => void
}) {
    const { t } = useTranslation()

    return (
        <Dialog
            open={selected}
            title={
                <span className="flex min-w-0 items-center gap-3">
                    {detail?.thumbnail && (
                        <img
                            src={detail.thumbnail}
                            alt=""
                            className="size-10 shrink-0 rounded-lg border object-cover"
                        />
                    )}
                    <span className="truncate">
                        {detail?.name ?? t('mods.details')}
                    </span>
                </span>
            }
            closeLabel={t('common.close')}
            onClose={onClose}
            size="lg"
        >
            {detail && (
                <p className="mb-1 text-xs text-text-muted">
                    {t('mods.modSide', { side: detail.side })}
                </p>
            )}
            {loading ? (
                <p role="status" className="mt-2 text-sm text-text-muted">
                    {t('common.loading')}
                </p>
            ) : failed || !detail ? (
                <div className="mt-2 flex items-center justify-between gap-3 text-sm text-danger">
                    <span>{t('mods.detailFailed')}</span>
                    <Button variant="secondary" size="sm" onClick={onRetry}>
                        {t('common.retry')}
                    </Button>
                </div>
            ) : (
                <>
                    <p className="mt-3 max-h-40 overflow-y-auto whitespace-pre-wrap text-sm leading-relaxed text-text-muted">
                        {detail.description || t('mods.noDescription')}
                    </p>
                    <Title level="h3" className="mb-2 mt-5">
                        {t('mods.releases')}
                    </Title>
                    <ReleaseList
                        key={detail.modDbId}
                        detail={detail}
                        selectedMod={selectedMod}
                        gameVersion={gameVersion}
                        adding={adding}
                        onAdd={onAdd}
                        onUpdate={onUpdate}
                    />
                    {detail.assetId != null && (
                        <a
                            className="mt-5 inline-flex items-center gap-2 text-sm font-medium text-accent hover:underline"
                            href={`https://mods.vintagestory.at/show/mod/${detail.assetId}`}
                            target="_blank"
                            rel="noreferrer"
                        >
                            {t('mods.openModDb')}{' '}
                            <FontAwesomeIcon
                                icon={faArrowUpRightFromSquare}
                                className="size-3"
                                aria-hidden="true"
                            />
                        </a>
                    )}
                </>
            )}
        </Dialog>
    )
}

function ReleaseList({
    detail,
    selectedMod,
    gameVersion,
    adding,
    onAdd,
    onUpdate,
}: {
    detail: ModDetail
    selectedMod?: StagedMod
    gameVersion: string
    adding: boolean
    onAdd: (modDbId: number, releaseId: number, compatible: boolean) => void
    onUpdate: (modId: string, releaseId: number) => void
}) {
    const { t } = useTranslation()
    const [page, setPage] = useState(0)
    const total = Math.ceil(detail.releases.length / RELEASES_PER_PAGE)

    return (
        <>
            <ul className="divide-y rounded-lg border">
                {detail.releases
                    .slice(
                        page * RELEASES_PER_PAGE,
                        (page + 1) * RELEASES_PER_PAGE
                    )
                    .map((release) => {
                        const compatible =
                            release.compatibleGameVersions.includes(gameVersion)
                        const selected =
                            selectedMod?.releaseId === release.releaseId
                        return (
                            <li
                                key={release.releaseId}
                                className="flex items-center justify-between gap-3 px-3 py-3"
                            >
                                <div className="min-w-0">
                                    <p className="font-mono text-sm">
                                        {release.version}
                                    </p>
                                    <p className="mt-0.5 text-xs text-text-muted">
                                        {t(
                                            compatible
                                                ? 'mods.compatible'
                                                : 'mods.unavailable'
                                        )}
                                    </p>
                                </div>
                                <Button
                                    size="sm"
                                    variant="secondary"
                                    disabled={adding || selected}
                                    onClick={() =>
                                        selectedMod
                                            ? onUpdate(
                                                  selectedMod.modId,
                                                  release.releaseId
                                              )
                                            : onAdd(
                                                  detail.modDbId,
                                                  release.releaseId,
                                                  compatible
                                              )
                                    }
                                >
                                    {t(selected ? 'mods.added' : 'mods.select')}
                                </Button>
                            </li>
                        )
                    })}
            </ul>
            {total > 1 && (
                <nav
                    aria-label={t('mods.releasePages')}
                    className="mt-3 flex items-center justify-between gap-3 text-sm"
                >
                    <Button
                        size="sm"
                        variant="secondary"
                        disabled={page === 0}
                        onClick={() => setPage(page - 1)}
                    >
                        {t('common.previous')}
                    </Button>
                    <span className="text-text-muted tabular-nums">
                        {t('mods.pageOf', { page: page + 1, total })}
                    </span>
                    <Button
                        size="sm"
                        variant="secondary"
                        disabled={page + 1 >= total}
                        onClick={() => setPage(page + 1)}
                    >
                        {t('common.next')}
                    </Button>
                </nav>
            )}
        </>
    )
}
