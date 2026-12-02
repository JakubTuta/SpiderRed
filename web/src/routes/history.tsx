import { createFileRoute, useNavigate } from '@tanstack/react-router'

import type { HistoryRange } from '@/api/generated/HistoryRange'
import { HistoryPage } from '@/features/history/history-page'
import { DEFAULT_RANGE, parseRange } from '@/features/history/ranges'

export const Route = createFileRoute('/history')({
  // The range lives in the address, so a view can be bookmarked and Back works. The default
  // range is left out, so the plain address stays short.
  validateSearch: (search): { range?: HistoryRange } => {
    const range = parseRange(search.range)
    // The key must be named even for the default: the router lays this result over the raw
    // address, so leaving it out would keep a wrong value such as `?range=decade`.
    return { range: range === DEFAULT_RANGE ? undefined : range }
  },
  component: History,
})

function History() {
  const { range } = Route.useSearch()
  const navigate = useNavigate({ from: Route.fullPath })
  return (
    <HistoryPage
      range={range ?? DEFAULT_RANGE}
      onRangeChange={(next) => {
        void navigate({ search: { range: next === DEFAULT_RANGE ? undefined : next } })
      }}
    />
  )
}
