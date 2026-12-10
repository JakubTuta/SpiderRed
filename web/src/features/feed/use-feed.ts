import { useQuery } from '@tanstack/react-query'

import { getFeed } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** The newest lines of the live feed. Kept fresh by `feed.changed` events. */
export function useFeed() {
  return useQuery({ queryKey: queryKeys.feed, queryFn: getFeed })
}
