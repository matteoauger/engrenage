import { useEffect, useMemo } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useSearchParams } from 'react-router'

import { apiGet } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { AssignedVersionResponse, VersionsResponse } from '../../api/types'

export function useModVersion() {
    const [params, setParams] = useSearchParams()
    const assignedQuery = useQuery({
        queryKey: ['mods-assigned-version'],
        queryFn: () =>
            apiGet<AssignedVersionResponse>(endpoints.server.assignedVersion),
    })
    const versionsQuery = useQuery({
        queryKey: ['versions'],
        queryFn: () => apiGet<VersionsResponse>(endpoints.versions.list),
    })
    const installedVersions = useMemo(
        () =>
            (versionsQuery.data?.versions ?? []).filter(
                (row) => row.install?.folderPresent
            ),
        [versionsQuery.data]
    )
    const requestedVersion = params.get('version')
    const version = installedVersions.some(
        (row) => row.name === requestedVersion
    )
        ? requestedVersion!
        : installedVersions.some(
                (row) => row.name === assignedQuery.data?.version
            )
          ? assignedQuery.data!.version!
          : (installedVersions[0]?.name ?? '')

    useEffect(() => {
        if (
            !versionsQuery.isSuccess ||
            !assignedQuery.isSuccess ||
            !version ||
            params.get('version') === version
        ) {
            return
        }
        setParams(
            (current) => {
                const next = new URLSearchParams(current)
                next.set('version', version)
                return next
            },
            { replace: true }
        )
    }, [
        version,
        params,
        setParams,
        versionsQuery.isSuccess,
        assignedQuery.isSuccess,
    ])

    function selectVersion(nextVersion: string) {
        setParams((current) => {
            const next = new URLSearchParams(current)
            next.set('version', nextVersion)
            return next
        })
    }

    return {
        assignedQuery,
        versionsQuery,
        installedVersions,
        version,
        params,
        setParams,
        selectVersion,
    }
}
