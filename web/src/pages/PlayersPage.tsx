import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { BanPreset } from '../api/types'
import type { PlayerInfo } from '../api/types'
import { Alert } from '../components/ui/Alert'
import { PlayerDetailsDialog } from '../components/players/PlayerDetailsDialog'
import {
    PlayerModerationDialog,
    type ModerationDialogAction,
} from '../components/players/PlayerModerationDialog'
import { PlayerRoleDialog } from '../components/players/PlayerRoleDialog'
import { PlayersTable } from '../components/players/PlayersTable'
import { WhitelistManagementPanel } from '../components/players/WhitelistManagementPanel'
import { Page } from '../components/layout/Page'
import { PageStack } from '../components/layout/PageStack'
import { usePlayersPage } from '../hooks/usePlayersPage'

export function PlayersPage() {
    const { t } = useTranslation()
    const playersPage = usePlayersPage()
    const [detailsPlayer, setDetailsPlayer] = useState<PlayerInfo | null>(null)
    const [moderationAction, setModerationAction] =
        useState<ModerationDialogAction | null>(null)
    const [rolePlayer, setRolePlayer] = useState<PlayerInfo | null>(null)
    const closeModerationDialog = useCallback(
        () => setModerationAction(null),
        []
    )
    const closeRoleDialog = useCallback(() => setRolePlayer(null), [])

    return (
        <Page title={t('players.title')} subtitle={t('players.subtitle')}>
            <PageStack>
                {playersPage.hasRefreshError && (
                    <Alert tone="warning">{t('players.refreshFailed')}</Alert>
                )}

                <WhitelistManagementPanel
                    players={playersPage.players}
                    whitelistEnabled={playersPage.whitelistEnabled}
                    canManage={playersPage.canManageWhitelist}
                    serverAvailable={playersPage.serverAvailable}
                    pendingAction={playersPage.pendingAction}
                    onAddPlayer={playersPage.addPlayerToWhitelist}
                    onSetWhitelistEnabled={(enabled) =>
                        void playersPage.setWhitelistEnabled(enabled)
                    }
                />

                <PlayersTable
                    players={playersPage.players}
                    serverAvailable={playersPage.serverAvailable}
                    actionPending={playersPage.pendingAction !== null}
                    initialLoading={playersPage.initialLoading}
                    initialError={playersPage.initialError}
                    error={playersPage.error}
                    onRetry={playersPage.retry}
                    onOpenDetails={setDetailsPlayer}
                    onWhitelistChange={(player) =>
                        void playersPage.changePlayerWhitelist(player)
                    }
                    onKick={(player) =>
                        setModerationAction({ kind: 'kick', player })
                    }
                    onBan={(player) =>
                        setModerationAction({ kind: 'ban', player })
                    }
                    onUnban={(player) => void playersPage.unbanPlayer(player)}
                    onChangeRole={setRolePlayer}
                />
            </PageStack>

            <PlayerModerationDialog
                key={
                    moderationAction
                        ? `${moderationAction.kind}:${moderationAction.player.playerId}`
                        : 'closed'
                }
                action={moderationAction}
                onClose={closeModerationDialog}
                onKick={(player, reason) =>
                    void playersPage.kickPlayer(player, reason)
                }
                onBan={(player, preset: BanPreset, reason) =>
                    void playersPage.banPlayer(player, preset, reason)
                }
            />
            <PlayerRoleDialog
                key={rolePlayer ? `role:${rolePlayer.playerId}` : 'closed'}
                player={rolePlayer}
                onClose={closeRoleDialog}
                onSetRole={(player, roleCode) =>
                    void playersPage.setPlayerRole(player, roleCode)
                }
            />
            <PlayerDetailsDialog
                player={detailsPlayer}
                onClose={() => setDetailsPlayer(null)}
            />
        </Page>
    )
}
