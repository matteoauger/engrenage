import { useState } from 'react'
import { useInfiniteQuery, useQuery } from '@tanstack/react-query'

import { apiGet } from '../../api/client'
import { endpoints } from '../../api/endpoints'
import type { ModCatalogResponse, ModDetail } from '../../api/types'
export type CatalogSort = 'recent' | 'downloads'

function uniqueCatalogItems(pages: ModCatalogResponse[] | undefined) {
    const seen = new Set<number>()
    return (
        pages?.flatMap((page) =>
            page.items.filter((item) => {
                if (seen.has(item.modDbId)) return false
                seen.add(item.modDbId)
                return true
            })
        ) ?? []
    )
}

export function useModCatalog(version: string, exploring: boolean) {
    const [search, setSearch] = useState('')
    const [submittedSearch, setSubmittedSearch] = useState('')
    const [searchSubmission, setSearchSubmission] = useState(0)
    const [compatibleOnly, setCompatibleOnly] = useState(true)
    const [catalogSort, setCatalogSort] = useState<CatalogSort>('recent')
    const [selected, setSelected] = useState<number | null>(null)

    const catalogQuery = useInfiniteQuery({
        queryKey: [
            'mods',
            'catalog',
            version,
            submittedSearch,
            compatibleOnly,
            submittedSearch ? 'relevance' : catalogSort,
            searchSubmission,
        ],
        initialPageParam: 0,
        queryFn: ({ pageParam }) =>
            apiGet<ModCatalogResponse>(
                endpoints.mods.catalog(
                    version,
                    submittedSearch,
                    compatibleOnly,
                    submittedSearch ? 'recent' : catalogSort,
                    pageParam
                )
            ),
        getNextPageParam: (lastPage) => lastPage.nextOffset ?? undefined,
        enabled: !!version && exploring,
        // Loaded pages stay stable until a new search, version, filter or sort.
        staleTime: Infinity,
    })
    const detailQuery = useQuery({
        queryKey: ['mods', 'detail', version, selected],
        queryFn: () =>
            apiGet<ModDetail>(endpoints.mods.detail(selected!, version)),
        enabled: !!version && selected !== null && exploring,
    })

    function submitSearch() {
        setSubmittedSearch(search.trim())
        setSearchSubmission((current) => current + 1)
    }

    return {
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
        items: uniqueCatalogItems(catalogQuery.data?.pages),
    }
}
