import { useId } from 'react'

import type { NamedUsageList } from '@/api/generated/NamedUsageList'
import { HelpTip } from '@/components/layout/help-tip'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { formatBytes } from '@/lib/format'

import { rangePhrase } from './ranges'

interface TopListProps {
  title: string
  help: string
  /** A caution that belongs under the list, if any. */
  note?: string
  /** Said when nothing was measured. */
  emptyText: string
  list: NamedUsageList
}

/** The programs or websites that used the most data, biggest first. */
export function TopList({ title, help, note, emptyText, list }: TopListProps) {
  const titleId = useId()
  const rows = list.items.map((item) => ({
    name: item.name,
    received: item.receivedBytes,
    sent: item.sentBytes,
  }))
  const other = { received: list.otherReceivedBytes, sent: list.otherSentBytes }
  if (other.received + other.sent > 0) {
    rows.push({ name: 'Everything else', ...other })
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
                  <span className="font-medium break-all">{row.name}</span>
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
              </li>
            ))}
          </ol>
        )}
        {note ? <p className="text-sm text-muted-foreground">{note}</p> : null}
      </CardContent>
    </Card>
  )
}
