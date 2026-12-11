import type { KindUsage } from '@/api/generated/KindUsage'
import { Legend, LegendItem, ShareBar, Swatch, type SharePart } from '@/components/kit/charts'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { categoryInfo } from '@/features/directory/categories'
import { formatBytes } from '@/lib/format'

/** The colours of the bar, in order. The sixth is also the one for everything after it. */
const COLOURS = ['bg-kind-1', 'bg-kind-2', 'bg-kind-3', 'bg-kind-4', 'bg-kind-5', 'bg-kind-6']

/** What the data was used for, as one bar. Only names that SpiderRed knows are counted. */
export function KindCard({ kinds }: { kinds: KindUsage[] }) {
  const total = kinds.reduce((sum, kind) => sum + kind.receivedBytes + kind.sentBytes, 0)
  if (total === 0) return null

  // The first five are named. Whatever comes after them is folded into "Other".
  const shown = kinds.slice(0, COLOURS.length - 1)
  const rest = kinds.slice(shown.length)
  const parts: (SharePart & { bytes: number })[] = shown.map((kind, index) => {
    const bytes = kind.receivedBytes + kind.sentBytes
    return {
      key: kind.category,
      label: categoryInfo(kind.category).label,
      ratio: bytes / total,
      className: COLOURS[index] ?? 'bg-kind-6',
      bytes,
    }
  })
  const restBytes = rest.reduce((sum, kind) => sum + kind.receivedBytes + kind.sentBytes, 0)
  if (restBytes > 0) {
    parts.push({
      key: 'rest',
      label: 'Other kinds',
      ratio: restBytes / total,
      className: 'bg-kind-6',
      bytes: restBytes,
    })
  }

  return (
    <Section aria-label="What kind of data">
      <SectionHeader
        title="What kind of data"
        hint="Websites grouped by what they are for. Only names that SpiderRed knows are counted."
      />
      <ShareBar
        parts={parts}
        ariaLabel={`What the data was used for: ${parts
          .map((part) => `${part.label} ${String(Math.round(part.ratio * 100))} percent`)
          .join(', ')}`}
      />
      <Legend>
        {parts.map((part) => (
          <LegendItem key={part.key} swatch={<Swatch className={part.className} />}>
            <span>
              {part.label}{' '}
              <span className="font-semibold text-foreground tabular-nums">
                {String(Math.round(part.ratio * 100))}%
              </span>
              <span className="sr-only">, {formatBytes(part.bytes)}</span>
            </span>
          </LegendItem>
        ))}
      </Legend>
    </Section>
  )
}
