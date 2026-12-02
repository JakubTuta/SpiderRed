import { useQuery } from '@tanstack/react-query'

import { getInsights } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/**
 * The week report and what is worth a look. Kept fresh when devices or history change, and when
 * settings are saved.
 */
export function useInsights() {
  return useQuery({ queryKey: queryKeys.insights, queryFn: getInsights })
}
