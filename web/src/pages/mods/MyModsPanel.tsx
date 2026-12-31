import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faBoxOpen, faPuzzlePiece } from '@fortawesome/free-solid-svg-icons'

import type {
    ModCompatibilityIssue,
    DeploymentStatus,
    ModManifest,
    StagedMod,
} from '../../api/types'
import { endpoints } from '../../api/endpoints'
import { Alert } from '../../components/ui/Alert'
import { Button } from '../../components/ui/Button'
import { Title } from '../../components/ui/Title'

type Evidence = NonNullable<ModManifest['check']>['entries'][string]

interface MyModsPanelProps {
    manifest?: ModManifest
    deployment?: DeploymentStatus
    loading: boolean
    failed: boolean
    checking: boolean
    busy: boolean
    onRetry: () => void
    onExplore: () => void
    onImport: () => void
    onAdopt: () => void
    onUpload: () => void
    canImport: boolean
    onCheck: () => void
    onReview: (modDbId: number) => void
    onUpdate: (modId: string, releaseId: number) => void
    onUpdateAll: (entries: { modId: string; releaseId: number }[]) => void
    onRemove: (modId: string) => void
}

function isAttention(evidence?: Evidence) {
    return (
        !evidence ||
        !['compatible', 'update_available'].includes(evidence.status)
    )
}

export function MyModsPanel({
    manifest,
    deployment,
    loading,
    failed,
    checking,
    busy,
    onRetry,
    onExplore,
    onImport,
    onAdopt,
    onUpload,
    canImport,
    onCheck,
    onReview,
    onUpdate,
    onUpdateAll,
    onRemove,
}: MyModsPanelProps) {
    const { t } = useTranslation()
    const [attentionOnly, setAttentionOnly] = useState(false)
    const [now, setNow] = useState(() => Date.now() / 1000)
    useEffect(() => {
        const timer = window.setInterval(
            () => setNow(Date.now() / 1000),
            60_000
        )
        return () => window.clearInterval(timer)
    }, [])
    const entries = manifest?.mods ?? []
    const stale =
        !!manifest?.checkUnavailable ||
        !!manifest?.check?.stale ||
        (!!manifest?.check && now - manifest.check.checkedAt > 3600)
    const updates = entries.flatMap((mod) => {
        const candidate = manifest?.check?.entries[mod.modId]?.candidate
        return candidate && !stale
            ? [{ modId: mod.modId, releaseId: candidate.releaseId }]
            : []
    })
    const visible = attentionOnly
        ? entries.filter(
              (mod) =>
                  stale ||
                  !!mod.integrityIssue ||
                  isAttention(manifest?.check?.entries[mod.modId])
          )
        : entries
    const lastChecked = manifest?.check?.checkedAt
        ? new Date(manifest.check.checkedAt * 1000).toLocaleString()
        : null

    return (
        <section aria-labelledby="my-mods-heading">
            <Title id="my-mods-heading" level="h2" className="sr-only">
                {t('mods.myMods')}
            </Title>
            {deployment &&
                ['unmanaged', 'drift', 'unsupported'].includes(
                    deployment.liveState
                ) && (
                    <Alert tone="danger">
                        <div className="flex flex-wrap items-center justify-between gap-3">
                            <span>
                                {t(
                                    `mods.adoption.liveState.${deployment.liveState}`
                                )}
                            </span>
                            <Button
                                size="sm"
                                variant="secondary"
                                onClick={onAdopt}
                            >
                                {t('mods.adoption.review')}
                            </Button>
                        </div>
                    </Alert>
                )}
            <div className="flex justify-end">
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={busy}
                    onClick={onUpload}
                >
                    {t('mods.upload.action')}
                </Button>
            </div>
            {entries.length > 0 && (
                <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
                    <div className="flex flex-wrap items-center gap-3">
                        <label className="inline-flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={attentionOnly}
                                onChange={(event) =>
                                    setAttentionOnly(event.target.checked)
                                }
                                className="size-4 accent-accent"
                            />
                            {t('mods.needsAttention')}
                        </label>
                        <span className="text-xs text-text-muted">
                            {lastChecked
                                ? t('mods.lastChecked', { date: lastChecked })
                                : t('mods.notChecked')}
                        </span>
                    </div>
                    <div className="flex flex-wrap gap-2">
                        <Button
                            variant="secondary"
                            size="sm"
                            disabled={checking || busy}
                            onClick={onCheck}
                        >
                            {checking
                                ? t('mods.checking')
                                : t('mods.refreshCompatibility')}
                        </Button>
                        {updates.length > 0 && (
                            <Button
                                variant="primary"
                                size="sm"
                                disabled={busy || checking}
                                onClick={() => onUpdateAll(updates)}
                            >
                                {t('mods.updateAll', { count: updates.length })}
                            </Button>
                        )}
                    </div>
                </div>
            )}
            {stale && (
                <p role="status" className="mb-3 text-sm text-warning">
                    {t(
                        manifest?.checkUnavailable
                            ? 'mods.checkUnavailable'
                            : 'mods.checkStale'
                    )}
                </p>
            )}
            {loading ? (
                <div
                    role="status"
                    className="rounded-lg border border-dashed p-10 text-center text-sm text-text-muted"
                >
                    {t('common.loading')}
                </div>
            ) : failed ? (
                <div className="rounded-lg border border-dashed p-10 text-center">
                    <p className="text-sm text-text-muted">
                        {t('mods.loadFailed')}
                    </p>
                    <Button
                        variant="secondary"
                        size="sm"
                        className="mt-3"
                        onClick={onRetry}
                    >
                        {t('common.retry')}
                    </Button>
                </div>
            ) : entries.length ? (
                visible.length ? (
                    <ul className="divide-y rounded-lg border bg-surface">
                        {visible.map((mod) => (
                            <ModRow
                                key={`${manifest?.gameVersion}:${mod.modId}:${mod.thumbnailFileName ?? ''}`}
                                mod={mod}
                                gameVersion={manifest?.gameVersion ?? ''}
                                evidence={manifest?.check?.entries[mod.modId]}
                                stale={stale}
                                disabled={busy || checking}
                                onReview={() => {
                                    if (mod.modDbId !== undefined) {
                                        onReview(mod.modDbId)
                                    }
                                }}
                                onUpdate={(releaseId) =>
                                    onUpdate(mod.modId, releaseId)
                                }
                                onRemove={() => onRemove(mod.modId)}
                            />
                        ))}
                    </ul>
                ) : (
                    <p className="rounded-lg border border-dashed p-8 text-center text-sm text-text-muted">
                        {t('mods.noAttention')}
                    </p>
                )
            ) : (
                <div className="relative overflow-hidden rounded-xl border border-dashed bg-surface px-5 py-12 text-center sm:px-10">
                    <div className="pointer-events-none absolute inset-x-0 top-0 h-32 bg-gradient-to-b from-accent/5 to-transparent" />
                    <div className="relative mx-auto grid size-14 place-items-center rounded-2xl border bg-surface text-accent shadow-sm">
                        <FontAwesomeIcon
                            icon={faBoxOpen}
                            className="text-xl"
                            aria-hidden="true"
                        />
                    </div>
                    <Title level="h2" className="relative mt-5 text-lg">
                        {t('mods.emptyTitle')}
                    </Title>
                    <p className="relative mx-auto mt-2 max-w-md text-sm text-text-muted">
                        {t('mods.emptyBody')}
                    </p>
                    <div className="relative mt-5 flex flex-wrap justify-center gap-2">
                        {canImport && (
                            <Button
                                variant="primary"
                                onClick={onImport}
                                disabled={busy}
                            >
                                {t('mods.importAction')}
                            </Button>
                        )}
                        <Button
                            variant={canImport ? 'secondary' : 'primary'}
                            onClick={onExplore}
                        >
                            {t('mods.browseCatalog')}
                        </Button>
                    </div>
                </div>
            )}
        </section>
    )
}

function ModRow({
    mod,
    gameVersion,
    evidence,
    stale,
    disabled,
    onReview,
    onUpdate,
    onRemove,
}: {
    mod: StagedMod
    gameVersion: string
    evidence?: Evidence
    stale: boolean
    disabled: boolean
    onReview: () => void
    onUpdate: (releaseId: number) => void
    onRemove: () => void
}) {
    const { t } = useTranslation()
    const [imageFailed, setImageFailed] = useState(false)
    const status = mod.integrityIssue
        ? 'needs_attention'
        : stale
          ? 'unknown'
          : (evidence?.status ?? 'unknown')
    return (
        <li className="flex flex-col gap-3 px-4 py-4 sm:flex-row sm:items-center sm:justify-between">
            <div className="flex min-w-0 items-start gap-3">
                {mod.thumbnailFileName && !imageFailed ? (
                    <img
                        src={endpoints.mods.thumbnail(gameVersion, mod.modId)}
                        alt=""
                        className="size-10 shrink-0 rounded-lg border bg-surface-raised object-cover"
                        loading="lazy"
                        onError={() => setImageFailed(true)}
                    />
                ) : (
                    <div className="grid size-10 shrink-0 place-items-center rounded-lg bg-accent/10 text-accent">
                        <FontAwesomeIcon
                            icon={faPuzzlePiece}
                            aria-hidden="true"
                        />
                    </div>
                )}
                <div className="min-w-0">
                    <p className="truncate font-medium">{mod.name}</p>
                    <p className="mt-0.5 truncate font-mono text-xs text-text-muted">
                        {mod.modId} · {mod.version}
                        {mod.source === 'local' && (
                            <span className="ml-2 font-sans">
                                {t('mods.upload.local')}
                            </span>
                        )}
                    </p>
                    <p className="mt-2 text-sm">
                        {t(`mods.status.${status}`)}
                        {evidence?.candidate && !stale && (
                            <span className="ml-2 text-text-muted">
                                → {evidence.candidate.version}
                            </span>
                        )}
                    </p>
                    {mod.integrityIssue && (
                        <p className="text-xs text-danger">
                            {t(`mods.issues.${mod.integrityIssue}`)}
                        </p>
                    )}
                    {evidence?.issues.map((issue, index) => (
                        <p key={index} className="text-xs text-warning">
                            {formatIssue(issue, t)}
                        </p>
                    ))}
                </div>
            </div>
            <div className="flex flex-wrap items-center gap-2 pl-[52px] sm:justify-end sm:pl-0">
                {mod.modDbId !== undefined && evidence?.candidate && !stale && (
                    <Button
                        variant="primary"
                        size="sm"
                        disabled={disabled}
                        onClick={() => onUpdate(evidence.candidate!.releaseId)}
                    >
                        {t('mods.update')}
                    </Button>
                )}
                {mod.modDbId !== undefined && (
                    <Button
                        variant="secondary"
                        size="sm"
                        disabled={disabled}
                        onClick={onReview}
                    >
                        {t('mods.reviewReleases')}
                    </Button>
                )}
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={disabled}
                    onClick={onRemove}
                >
                    {t('mods.remove')}
                </Button>
            </div>
        </li>
    )
}

function formatIssue(
    issue: ModCompatibilityIssue,
    t: ReturnType<typeof useTranslation>['t']
) {
    switch (issue.kind) {
        case 'missing_dependency':
            return t('mods.missingDependency', { mod: issue.modId })
        case 'dependency_version':
            return t('mods.dependencyVersion', { mod: issue.modId })
        case 'game_constraint':
            return t('mods.gameConstraint', { minimum: issue.minimum })
        case 'unknown_constraint':
            return t('mods.unknownConstraint')
        default:
            return t(`mods.issues.${issue.kind}`)
    }
}
