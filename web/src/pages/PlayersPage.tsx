import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import type { PlayerInfo } from '../api/types'
import { Alert } from '../components/ui/Alert'
import { PlayerDetailsDialog } from '../components/players/PlayerDetailsDialog'
import { PlayersTable } from '../components/players/PlayersTable'
import { WhitelistManagementPanel } from '../components/players/WhitelistManagementPanel'
import { Title } from '../components/ui/Title'
import { usePlayersPage } from '../hooks/usePlayersPage'

export function PlayersPage() {
    const { t } = useTranslation()
    const playersPage = usePlayersPage()
    const [detailsPlayer, setDetailsPlayer] = useState<PlayerInfo | null>(null)

    return (
        <div className="flex flex-col gap-5">
            <header>
                <Title level="h1">{t('players.title')}</Title>
                <Title level="sub" className="mt-1 max-w-2xl">
                    {t('players.subtitle')}
                </Title>
            </header>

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
            />

            <PlayerDetailsDialog
                player={detailsPlayer}
                onClose={() => setDetailsPlayer(null)}
            />
        </div>
    )
}
