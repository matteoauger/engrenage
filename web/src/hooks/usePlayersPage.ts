import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiDelete, apiGet, apiPost, apiPut } from '../api/client'
import { localizeKnownApiError } from '../api/errors'
import { endpoints } from '../api/endpoints'
import type {
    BanPreset,
    PlayerCommandResponse,
    PlayerInfo,
    PlayersResponse,
} from '../api/types'
import { useToast } from '../components/toast'
import { useServerStatusWs } from './statusWs'
import type { PlayerActionKind } from '../lib/playerActions'
import {
    isWhitelistNameDuplicate,
    snapshotHasWhitelistName,
} from '../lib/playerWhitelist'
import type { PlayerRoleCode } from '../lib/playerRole'

const EMPTY_PLAYERS: PlayerInfo[] = []
const PLAYER_QUERY_KEY = ['players'] as const
const PLAYER_VERIFY_TIMEOUT_MS = 10_000
const PLAYER_VERIFY_INTERVAL_MS = 500

function whitelistTargetName(player: PlayerInfo): string | null {
    return (
        player.name?.trim() || player.whitelistEntry?.playerName?.trim() || null
    )
}

class PlayerVerificationError extends Error {}

async function waitForPlayerSnapshot(
    queryClient: ReturnType<typeof useQueryClient>,
    isConfirmed: (response: PlayersResponse) => boolean
): Promise<void> {
    const deadline = Date.now() + PLAYER_VERIFY_TIMEOUT_MS

    while (Date.now() < deadline) {
        try {
            const response = await queryClient.fetchQuery({
                queryKey: PLAYER_QUERY_KEY,
                queryFn: () => apiGet<PlayersResponse>(endpoints.players.list),
                retry: false,
                staleTime: 0,
            })
            if (isConfirmed(response)) return
        } catch {
            // The game can briefly rewrite its data files during a command.
            // Keep retrying and leave the last successfully loaded snapshot
            // in the query cache.
        }

        await new Promise((resolve) =>
            window.setTimeout(resolve, PLAYER_VERIFY_INTERVAL_MS)
        )
    }

    throw new PlayerVerificationError()
}

export function usePlayersPage() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()
    const statusWs = useServerStatusWs()
    const [pendingAction, setPendingAction] = useState<PlayerActionKind | null>(
        null
    )

    const playersQuery = useQuery({
        queryKey: PLAYER_QUERY_KEY,
        queryFn: () => apiGet<PlayersResponse>(endpoints.players.list),
        refetchInterval: 3_000,
        refetchIntervalInBackground: false,
        retry: 1,
    })

    const players = playersQuery.data?.players ?? EMPTY_PLAYERS
    const whitelistEnabled = playersQuery.data?.whitelistEnabled ?? null
    const serverAvailable =
        statusWs.connected && statusWs.status?.state === 'running'
    const actionPending = pendingAction !== null
    const canManageWhitelist =
        serverAvailable && Boolean(playersQuery.data) && !actionPending

    async function runPlayerAction(
        action: PlayerActionKind,
        sendCommand: () => Promise<unknown>,
        isConfirmed: (response: PlayersResponse) => boolean,
        successMessage: string
    ): Promise<boolean> {
        if (!serverAvailable || actionPending) return false

        setPendingAction(action)
        push({ variant: 'info', title: t('players.actionPending') })
        try {
            await sendCommand()
            await waitForPlayerSnapshot(queryClient, isConfirmed)
            push({ variant: 'success', title: successMessage })
            return true
        } catch (error) {
            if (error instanceof PlayerVerificationError) {
                push({
                    variant: 'error',
                    title: t('players.actionVerificationFailed'),
                })
            } else {
                push({
                    variant: 'error',
                    title: t('players.actionFailed'),
                    detail: localizeKnownApiError(t, error),
                })
            }
            return false
        } finally {
            setPendingAction(null)
        }
    }

    async function addPlayerToWhitelist(name: string): Promise<boolean> {
        const targetName = name.trim()
        if (!targetName || isWhitelistNameDuplicate(targetName, players)) {
            return false
        }

        return runPlayerAction(
            'add',
            () =>
                apiPost<PlayerCommandResponse>(endpoints.players.whitelist, {
                    playerName: targetName,
                }),
            (response) =>
                snapshotHasWhitelistName(targetName, response.players),
            t('players.whitelist.added', { name: targetName })
        )
    }

    async function changePlayerWhitelist(player: PlayerInfo): Promise<void> {
        const listed = player.whitelistStatus === 'listed'
        const targetName = whitelistTargetName(player)
        if (!targetName) return

        if (listed) {
            await runPlayerAction(
                'remove',
                () =>
                    apiDelete<PlayerCommandResponse>(
                        endpoints.players.whitelistPlayer(player.playerId)
                    ),
                (response) =>
                    !response.players.some(
                        (candidate) =>
                            candidate.playerId === player.playerId &&
                            candidate.whitelistStatus === 'listed'
                    ),
                t('players.whitelist.removed', { name: targetName })
            )
        } else {
            await addPlayerToWhitelist(targetName)
        }
    }

    async function setWhitelistEnabled(enabled: boolean): Promise<void> {
        await runPlayerAction(
            'mode',
            () =>
                apiPut<PlayerCommandResponse>(endpoints.players.whitelistMode, {
                    enabled,
                }),
            (response) => response.whitelistEnabled === enabled,
            t(
                enabled
                    ? 'players.whitelist.enabledSuccess'
                    : 'players.whitelist.disabledSuccess'
            )
        )
    }

    async function kickPlayer(
        player: PlayerInfo,
        reason?: string
    ): Promise<void> {
        const targetName = whitelistTargetName(player)
        if (!targetName) return

        await runPlayerAction(
            'kick',
            () =>
                apiPost<PlayerCommandResponse>(
                    endpoints.players.kickPlayer(player.playerId),
                    { reason: reason?.trim() || null }
                ),
            (response) =>
                response.players.some(
                    (candidate) =>
                        candidate.playerId === player.playerId &&
                        candidate.onlineStatus === 'offline'
                ),
            t('players.moderation.kicked', { name: targetName })
        )
    }

    async function banPlayer(
        player: PlayerInfo,
        preset: BanPreset,
        reason?: string
    ): Promise<void> {
        const targetName = whitelistTargetName(player)
        if (!targetName) return

        await runPlayerAction(
            'ban',
            () =>
                apiPost<PlayerCommandResponse>(
                    endpoints.players.banPlayer(player.playerId),
                    { preset, reason: reason?.trim() || null }
                ),
            (response) =>
                response.players.some(
                    (candidate) =>
                        candidate.playerId === player.playerId &&
                        candidate.banStatus === 'listed'
                ),
            t('players.moderation.banned', { name: targetName })
        )
    }

    async function unbanPlayer(player: PlayerInfo): Promise<void> {
        const targetName = whitelistTargetName(player)
        if (!targetName) return

        await runPlayerAction(
            'unban',
            () =>
                apiDelete<PlayerCommandResponse>(
                    endpoints.players.banPlayer(player.playerId)
                ),
            (response) =>
                !response.players.some(
                    (candidate) =>
                        candidate.playerId === player.playerId &&
                        candidate.banStatus === 'listed'
                ),
            t('players.moderation.unbanned', { name: targetName })
        )
    }

    async function setPlayerRole(
        player: PlayerInfo,
        roleCode: PlayerRoleCode
    ): Promise<void> {
        const targetName = whitelistTargetName(player)
        if (!targetName) return

        await runPlayerAction(
            'set_role',
            () =>
                apiPut<PlayerCommandResponse>(
                    endpoints.players.playerRole(player.playerId),
                    { roleCode }
                ),
            (response) =>
                response.players.some(
                    (candidate) =>
                        candidate.playerId === player.playerId &&
                        candidate.roleCode?.trim().toLowerCase() === roleCode
                ),
            t('players.roleActions.roleChanged', {
                name: targetName,
                role: t(`players.roleNames.${roleCode}`),
            })
        )
    }

    return {
        players,
        whitelistEnabled,
        pendingAction,
        serverAvailable,
        canManageWhitelist,
        hasRefreshError: playersQuery.isError && Boolean(playersQuery.data),
        initialLoading: playersQuery.isPending && !playersQuery.data,
        initialError: playersQuery.isError && !playersQuery.data,
        error: playersQuery.error,
        retry: () => void playersQuery.refetch(),
        addPlayerToWhitelist,
        changePlayerWhitelist,
        setWhitelistEnabled,
        kickPlayer,
        banPlayer,
        unbanPlayer,
        setPlayerRole,
    }
}
