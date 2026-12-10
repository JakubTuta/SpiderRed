import type { KindUsage } from '@/api/generated/KindUsage'
import { categoryInfo } from '@/features/directory/categories'
import { formatBytes } from '@/lib/format'

/** How many kinds are listed. */
const SHOWN_KINDS = 5

/** What the names above were used for, in plain words, biggest first. */
export function KindList({ kinds }: { kinds: KindUsage[] }) {
  if (kinds.length === 0) return null
  return (
    <div className="space-y-1 border-t pt-3">
      <p className="text-sm font-medium">What it was used for</p>
      <ul aria-label="Kinds, biggest first" className="space-y-1 text-sm">
        {kinds.slice(0, SHOWN_KINDS).map((kind) => (
          <li key={kind.category} className="flex items-baseline justify-between gap-3">
            <span>{categoryInfo(kind.category).label}</span>
            <span className="shrink-0 tabular-nums">
              {formatBytes(kind.receivedBytes + kind.sentBytes)}
            </span>
          </li>
        ))}
      </ul>
      <p className="text-xs text-muted-foreground">Only names that SpiderRed knows are counted.</p>
    </div>
  )
}
