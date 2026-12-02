import type { NamedUsage } from '@/api/generated/NamedUsage'
import type { WeekComparison } from '@/api/generated/WeekComparison'
import type { WeekReport } from '@/api/generated/WeekReport'
import { Card, CardContent } from '@/components/ui/card'
import { displayTitle } from '@/features/directory/about-text'
import { formatBytes, formatChange, formatDuration, plural } from '@/lib/format'

/** What this PC and the home used over the seven days before today. */
export function WeekCard({ week }: { week: WeekReport }) {
  const watched = week.thisWeek.watchedSeconds
  const pc = week.thisWeek.thisPc
  const home = week.thisWeek.home

  if (watched === 0) {
    return (
      <Card>
        <CardContent>
          <p className="font-medium">Your week fills in while SpiderRed runs.</p>
          <p className="mt-1 text-sm text-muted-foreground">
            Come back after it has watched a full day. Today is not counted until it is over.
          </p>
        </CardContent>
      </Card>
    )
  }

  return (
    <Card>
      <CardContent className="space-y-4">
        {pc.measuredSeconds > 0 ? (
          <div className="space-y-1">
            <p className="text-lg font-medium">
              This PC used {formatBytes(pc.receivedBytes + pc.sentBytes)}
            </p>
            <p className="text-sm text-muted-foreground">
              Downloaded {formatBytes(pc.receivedBytes)} · Uploaded {formatBytes(pc.sentBytes)}
            </p>
            <p className="text-sm">{comparisonText(week.comparison)}</p>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">
            SpiderRed could not count this PC&apos;s data. To count it, the background helper has to
            be running.
          </p>
        )}

        {home.measuredSeconds > 0 ? (
          <p className="text-sm">
            Your whole home used {formatBytes(home.receivedBytes + home.sentBytes)}. That is counted
            by your router.
          </p>
        ) : null}

        <div className="grid gap-4 sm:grid-cols-2">
          <TopThree title="Programs that used the most data" items={week.topPrograms} />
          <TopThree title="Websites that used the most data" items={week.topWebsites} />
        </div>

        {week.newDeviceCount > 0 ? (
          <p className="text-sm">
            {plural(week.newDeviceCount, 'new device')} joined: {week.newDevices.join(', ')}
            {week.newDeviceCount > week.newDevices.length ? ' and more' : ''}.
          </p>
        ) : null}

        <p className="text-xs text-muted-foreground">
          SpiderRed watched for {formatDuration(watched)} of these 7 days.
        </p>
      </CardContent>
    </Card>
  )
}

function comparisonText(comparison: WeekComparison): string {
  switch (comparison.kind) {
    case 'compared':
      return formatChange(comparison.percent)
    case 'notKept':
      return 'SpiderRed keeps one week of history, so there is no earlier week to compare with.'
    case 'tooLittleMeasured':
      return 'There is not enough from the week before to compare yet.'
  }
}

function TopThree({ title, items }: { title: string; items: NamedUsage[] }) {
  if (items.length === 0) return null
  return (
    <div>
      <p className="text-sm font-medium">{title}</p>
      <ol aria-label={title} className="mt-1 space-y-1 text-sm">
        {items.map((item) => (
          <li key={item.name} className="flex items-baseline justify-between gap-3">
            <span className="break-all">{displayTitle(item.name, item.about)}</span>
            <span className="shrink-0 text-muted-foreground tabular-nums">
              {formatBytes(item.receivedBytes + item.sentBytes)}
            </span>
          </li>
        ))}
      </ol>
    </div>
  )
}
