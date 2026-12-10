import { createFileRoute, redirect } from '@tanstack/react-router'

import type { HistoryRange } from '@/api/generated/HistoryRange'
import { DEFAULT_RANGE, parseRange } from '@/features/history/ranges'

// The old address of the page that is now Usage, Past. The chosen range goes along.
export const Route = createFileRoute('/history')({
  validateSearch: (search): { range?: HistoryRange } => {
    const range = parseRange(search.range)
    return { range: range === DEFAULT_RANGE ? undefined : range }
  },
  beforeLoad: ({ search }) => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/usage/past', search: { range: search.range }, replace: true })
  },
})
