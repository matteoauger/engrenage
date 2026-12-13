import { useEffect, useId, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useTranslation } from 'react-i18next'
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome'
import { faEllipsis } from '@fortawesome/free-solid-svg-icons'

import type { PlayerInfo } from '../../api/types'
import { Button } from '../ui/Button'
import { playerName, whitelistTargetName } from './playerUtils'

export function PlayerActionMenu({
    player,
    onOpenDetails,
    onWhitelistChange,
    onKick,
    onBan,
    onUnban,
    onChangeRole,
    serverAvailable,
    actionPending,
}: {
    player: PlayerInfo
    onOpenDetails: (player: PlayerInfo) => void
    onWhitelistChange: (player: PlayerInfo) => void
    onKick: (player: PlayerInfo) => void
    onBan: (player: PlayerInfo) => void
    onUnban: (player: PlayerInfo) => void
    onChangeRole: (player: PlayerInfo) => void
    serverAvailable: boolean
    actionPending: boolean
}) {
    const { t } = useTranslation()
    const [menuPosition, setMenuPosition] = useState<{
        top: number
        left: number
    } | null>(null)
    const triggerRef = useRef<HTMLButtonElement>(null)
    const menuRef = useRef<HTMLDivElement>(null)
    const menuId = useId()
    const name = playerName(player)
    const listed = player.whitelistStatus === 'listed'
    const banned = player.banStatus === 'listed'
    const online = player.onlineStatus === 'online'
    const targetName = whitelistTargetName(player)

    useEffect(() => {
        if (!menuPosition) return

        const closeOnOutsideClick = (event: PointerEvent) => {
            const target = event.target
            if (
                target instanceof Node &&
                !menuRef.current?.contains(target) &&
                !triggerRef.current?.contains(target)
            ) {
                setMenuPosition(null)
            }
        }
        const closeOnEscape = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                setMenuPosition(null)
                triggerRef.current?.focus()
            }
        }
        const closeOnViewportChange = () => setMenuPosition(null)

        document.addEventListener('pointerdown', closeOnOutsideClick)
        document.addEventListener('keydown', closeOnEscape)
        window.addEventListener('resize', closeOnViewportChange)
        window.addEventListener('wheel', closeOnViewportChange, {
            passive: true,
        })
        window.addEventListener('touchmove', closeOnViewportChange, {
            passive: true,
        })
        return () => {
            document.removeEventListener('pointerdown', closeOnOutsideClick)
            document.removeEventListener('keydown', closeOnEscape)
            window.removeEventListener('resize', closeOnViewportChange)
            window.removeEventListener('wheel', closeOnViewportChange)
            window.removeEventListener('touchmove', closeOnViewportChange)
        }
    }, [menuPosition])

    useEffect(() => {
        if (menuPosition) {
            menuRef.current
                ?.querySelector('button')
                ?.focus({ preventScroll: true })
        }
    }, [menuPosition])

    const closeMenu = () => {
        setMenuPosition(null)
        triggerRef.current?.focus({ preventScroll: true })
    }

    return (
        <>
            <Button
                ref={triggerRef}
                aria-label={t('players.actionsFor', { name })}
                aria-haspopup="true"
                aria-expanded={Boolean(menuPosition)}
                aria-controls={menuId}
                variant="ghost"
                size="sm"
                className="size-8 p-0"
                onClick={() => {
                    if (menuPosition) {
                        closeMenu()
                        return
                    }
                    const rect = triggerRef.current?.getBoundingClientRect()
                    if (!rect) return
                    const menuWidth = 192
                    const menuHeight = 32 * (4 + Number(online)) + 8
                    const edgeGap = 8
                    const top =
                        rect.bottom + menuHeight + edgeGap > window.innerHeight
                            ? Math.max(edgeGap, rect.top - menuHeight - edgeGap)
                            : rect.bottom + edgeGap
                    const left = Math.max(
                        edgeGap,
                        Math.min(
                            rect.right - menuWidth,
                            window.innerWidth - menuWidth - edgeGap
                        )
                    )
                    setMenuPosition({ top, left })
                }}
            >
                <FontAwesomeIcon icon={faEllipsis} aria-hidden="true" />
            </Button>
            {menuPosition &&
                createPortal(
                    <div
                        ref={menuRef}
                        id={menuId}
                        role="group"
                        aria-label={t('players.actionsFor', { name })}
                        className="fixed z-[100] flex min-w-48 flex-col rounded-md border bg-surface p-1 shadow-lg"
                        style={{
                            top: menuPosition.top,
                            left: menuPosition.left,
                        }}
                    >
                        {online && (
                            <Button
                                variant="ghost"
                                size="sm"
                                disabled={
                                    !serverAvailable ||
                                    actionPending ||
                                    !targetName
                                }
                                onClick={() => {
                                    closeMenu()
                                    onKick(player)
                                }}
                                className="justify-start"
                            >
                                {t('players.moderation.kick')}
                            </Button>
                        )}
                        <Button
                            variant="ghost"
                            size="sm"
                            disabled={
                                !serverAvailable || actionPending || !targetName
                            }
                            onClick={() => {
                                closeMenu()
                                if (banned) onUnban(player)
                                else onBan(player)
                            }}
                            className={
                                banned
                                    ? 'justify-start text-danger'
                                    : 'justify-start'
                            }
                        >
                            {t(
                                banned
                                    ? 'players.moderation.unban'
                                    : 'players.moderation.ban'
                            )}
                        </Button>
                        <Button
                            variant="ghost"
                            size="sm"
                            disabled={
                                !serverAvailable || actionPending || !targetName
                            }
                            onClick={() => {
                                closeMenu()
                                onChangeRole(player)
                            }}
                            className="justify-start"
                        >
                            {t('players.roleActions.changeRole')}
                        </Button>
                        <Button
                            variant="ghost"
                            size="sm"
                            disabled={
                                !serverAvailable || actionPending || !targetName
                            }
                            onClick={() => {
                                closeMenu()
                                onWhitelistChange(player)
                            }}
                            className={
                                listed
                                    ? 'justify-start text-danger'
                                    : 'justify-start'
                            }
                        >
                            {t(
                                listed
                                    ? 'players.whitelist.remove'
                                    : 'players.whitelist.add'
                            )}
                        </Button>
                        <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => {
                                closeMenu()
                                onOpenDetails(player)
                            }}
                            className="justify-start"
                        >
                            {t('players.detailsAction')}
                        </Button>
                    </div>,
                    document.body
                )}
        </>
    )
}
