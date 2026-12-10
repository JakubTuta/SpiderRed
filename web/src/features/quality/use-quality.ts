import { useQuery } from '@tanstack/react-query'

import { getQuality, getQualityHistory } from '@/api/client'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { historyKeys, queryKeys } from '@/api/query-keys'

/** How good the way to the router and to the internet is. Kept fresh by `quality.changed`. */
export function useQuality() {
  return useQuery({ queryKey: queryKeys.quality, queryFn: getQuality })
}

/** How good the connection was per stretch of time over a range. */
export function useQualityHistory(range: HistoryRange) {
  return useQuery({
    queryKey: historyKeys.quality(range),
    queryFn: () => getQualityHistory(range),
  })
}
