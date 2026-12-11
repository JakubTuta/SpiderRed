import type { About } from '@/api/generated/About'
import type { NamedUsageList } from '@/api/generated/NamedUsageList'
import { MeterBar } from '@/components/kit/charts'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { AboutPopover } from '@/features/directory/about-popover'
import { AlsoCounts } from '@/features/directory/also-counts'
import { formatBytes } from '@/lib/format'

interface TopUsageCardProps {
  /** The heading: "Top programs". */
  title: string
  /** Names the list for screen readers: "Programs that used the most data". */
  listLabel: string
  kind: 'program' | 'website'
  /** A caution under the list, if any. */
  note?: string
  /** Said when nothing was measured. */
  emptyText: string
  list: NamedUsageList
}

interface Row {
  name: string
  received: number
  sent: number
  about: About | null
  includes: string[]
}

/** The programs or websites that used the most data, biggest first, with a bar for each. */
export function TopUsageCard({ title, listLabel, kind, note, emptyText, list }: TopUsageCardProps) {
  const rows: Row[] = list.items.map((item) => ({
    name: item.name,
    received: item.receivedBytes,
    sent: item.sentBytes,
    about: item.about,
    includes: item.includes,
  }))
  if (list.otherReceivedBytes + list.otherSentBytes > 0) {
    rows.push({
      name: 'Everything else',
      received: list.otherReceivedBytes,
      sent: list.otherSentBytes,
      about: null,
      includes: [],
    })
  }
  const biggest = Math.max(1, ...rows.map((row) => row.received + row.sent))

  return (
    <Section aria-label={title} className="min-w-0">
      <SectionHeader title={title} />
      {rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">{emptyText}</p>
      ) : (
        <ol aria-label={listLabel} className="flex flex-col gap-3.5">
          {rows.map((row) => (
            <li key={row.name} className="flex flex-col gap-1.5">
              <div className="flex items-baseline justify-between gap-3">
                <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
                  <span className="font-semibold break-all">
                    {displayTitle(row.name, row.about)}
                  </span>
                  {showsOriginalName(row.name, row.about) ? (
                    <span className="text-sm break-all text-muted-foreground">{row.name}</span>
                  ) : null}
                  {row.about ? (
                    <AboutPopover name={row.name} about={row.about} kind={kind} />
                  ) : null}
                </span>
                <span className="shrink-0 text-sm font-medium text-text2 tabular-nums">
                  {formatBytes(row.received + row.sent)}
                </span>
              </div>
              <AlsoCounts names={row.includes} />
              <MeterBar
                ratio={(row.received + row.sent) / biggest}
                ariaLabel={`${displayTitle(row.name, row.about)}: downloaded ${formatBytes(row.received)}, uploaded ${formatBytes(row.sent)}`}
              />
            </li>
          ))}
        </ol>
      )}
      {note ? <p className="text-sm text-muted-foreground">{note}</p> : null}
    </Section>
  )
}
