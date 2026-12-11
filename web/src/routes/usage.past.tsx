import { createFileRoute, redirect } from '@tanstack/react-router'

import type { HistoryRange } from '@/api/generated/HistoryRange'
import { DEFAULT_RANGE, parseRange } from '@/features/history/ranges'

// The old Usage, Past view: it is The past. The chosen range goes along.
export const Route = createFileRoute('/usage/past')({
  validateSearch: (search): { range?: HistoryRange } => {
    const range = parseRange(search.range)
    return { range: range === DEFAULT_RANGE ? undefined : range }
  },
  beforeLoad: ({ search }) => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/past', search: { range: search.range }, replace: true })
  },
})
