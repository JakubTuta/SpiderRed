import { useId } from 'react'

import type { About } from '@/api/generated/About'
import type { NamedUsageList } from '@/api/generated/NamedUsageList'
import { HelpTip } from '@/components/layout/help-tip'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { AboutPopover } from '@/features/directory/about-popover'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { formatBytes } from '@/lib/format'

import { rangePhrase } from './ranges'

/** How many website names a group shows. The server sends up to twenty. */
const SHOWN_NAMES = 3

interface TopListProps {
  title: string
  /** What the list is made of. */
  kind: 'program' | 'website'
  help: string
  /** A caution that belongs under the list, if any. */
  note?: string
  /** Said when nothing was measured. */
  emptyText: string
  list: NamedUsageList
}

/** One line of the list. */
interface Row {
  name: string
  received: number
  sent: number
  about: About | null
  includes: string[]
}

/** The programs or websites that used the most data, biggest first. */
export function TopList({ title, kind, help, note, emptyText, list }: TopListProps) {
  const titleId = useId()
  const rows: Row[] = list.items.map((item) => ({
    name: item.name,
    received: item.receivedBytes,
    sent: item.sentBytes,
    about: item.about,
    includes: item.includes,
  }))
  const other = { received: list.otherReceivedBytes, sent: list.otherSentBytes }
  if (other.received + other.sent > 0) {
    rows.push({ name: 'Everything else', ...other, about: null, includes: [] })
  }
  const biggest = Math.max(1, ...rows.map((row) => row.received + row.sent))

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>{title}</span>
          <HelpTip label={`About: ${title}`}>{help}</HelpTip>
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          Downloads and uploads, {rangePhrase(list.range)}.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        {rows.length === 0 ? (
          <p className="text-sm text-muted-foreground">{emptyText}</p>
        ) : (
          <ol className="space-y-3">
            {rows.map((row) => (
              <li key={row.name}>
                <div className="flex items-baseline justify-between gap-3">
                  <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
                    <span className="font-medium break-all">
                      {displayTitle(row.name, row.about)}
                    </span>
                    {showsOriginalName(row.name, row.about) ? (
                      <span className="text-sm break-all text-muted-foreground">{row.name}</span>
                    ) : null}
                    {row.about ? (
                      <AboutPopover name={row.name} about={row.about} kind={kind} />
                    ) : null}
                  </span>
                  <span className="shrink-0 text-sm font-medium tabular-nums">
                    {formatBytes(row.received + row.sent)}
                  </span>
                </div>
                {/* The bar repeats the number next to it. Its width is the share of the biggest. */}
                <div aria-hidden="true" className="mt-1 h-2 overflow-hidden rounded-full bg-muted">
                  <div
                    className="h-full rounded-full bg-primary"
                    style={{
                      width: `${Math.max(2, ((row.received + row.sent) / biggest) * 100)}%`,
                    }}
                  />
                </div>
                <p className="mt-1 text-xs text-muted-foreground">
                  Downloaded {formatBytes(row.received)} · Uploaded {formatBytes(row.sent)}
                </p>
                {row.includes.length > 0 ? (
                  <p className="mt-1 text-xs break-all text-muted-foreground">
                    Also counts: {row.includes.slice(0, SHOWN_NAMES).join(', ')}
                    {row.includes.length > SHOWN_NAMES ? ' and more' : ''}
                  </p>
                ) : null}
              </li>
            ))}
          </ol>
        )}
        {note ? <p className="text-sm text-muted-foreground">{note}</p> : null}
      </CardContent>
    </Card>
  )
}
