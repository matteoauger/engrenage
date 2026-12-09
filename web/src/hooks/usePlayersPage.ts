import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'

import { apiDelete, apiGet, apiPost, apiPut } from '../api/client'
import { localizeKnownApiError } from '../api/errors'
import { endpoints } from '../api/endpoints'
import type {
    PlayerInfo,
    PlayersResponse,
    WhitelistCommandResponse,
} from '../api/types'
import { useToast } from '../components/toast'
import { useServerStatusWs } from './statusWs'
import {
    isWhitelistNameDuplicate,
    snapshotHasWhitelistName,
    type WhitelistActionKind,
} from '../lib/playerWhitelist'

const EMPTY_PLAYERS: PlayerInfo[] = []
const PLAYER_QUERY_KEY = ['players'] as const
const WHITELIST_VERIFY_TIMEOUT_MS = 10_000
const WHITELIST_VERIFY_INTERVAL_MS = 500

function whitelistTargetName(player: PlayerInfo): string | null {
    return (
        player.name?.trim() || player.whitelistEntry?.playerName?.trim() || null
    )
}

class WhitelistVerificationError extends Error {}

async function waitForWhitelistSnapshot(
    queryClient: ReturnType<typeof useQueryClient>,
    isConfirmed: (response: PlayersResponse) => boolean
): Promise<void> {
    const deadline = Date.now() + WHITELIST_VERIFY_TIMEOUT_MS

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
            window.setTimeout(resolve, WHITELIST_VERIFY_INTERVAL_MS)
        )
    }

    throw new WhitelistVerificationError()
}

export function usePlayersPage() {
    const { t } = useTranslation()
    const { push } = useToast()
    const queryClient = useQueryClient()
    const statusWs = useServerStatusWs()
    const [pendingAction, setPendingAction] =
        useState<WhitelistActionKind | null>(null)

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

    async function runWhitelistAction(
        action: WhitelistActionKind,
        sendCommand: () => Promise<unknown>,
        isConfirmed: (response: PlayersResponse) => boolean,
        successMessage: string
    ): Promise<boolean> {
        if (!serverAvailable || actionPending) return false

        setPendingAction(action)
        push({ variant: 'info', title: t('players.whitelist.pending') })
        try {
            await sendCommand()
            await waitForWhitelistSnapshot(queryClient, isConfirmed)
            push({ variant: 'success', title: successMessage })
            return true
        } catch (error) {
            if (error instanceof WhitelistVerificationError) {
                push({
                    variant: 'error',
                    title: t('players.whitelist.verificationFailed'),
                })
            } else {
                push({
                    variant: 'error',
                    title: t('players.whitelist.actionFailed'),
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

        return runWhitelistAction(
            'add',
            () =>
                apiPost<WhitelistCommandResponse>(endpoints.players.whitelist, {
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
            await runWhitelistAction(
                'remove',
                () =>
                    apiDelete<WhitelistCommandResponse>(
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
        await runWhitelistAction(
            'mode',
            () =>
                apiPut<WhitelistCommandResponse>(
                    endpoints.players.whitelistMode,
                    { enabled }
                ),
            (response) => response.whitelistEnabled === enabled,
            t(
                enabled
                    ? 'players.whitelist.enabledSuccess'
                    : 'players.whitelist.disabledSuccess'
            )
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
    }
}
