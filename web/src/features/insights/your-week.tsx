import type { ReactNode } from 'react'

import type { WeekComparison } from '@/api/generated/WeekComparison'
import type { WeekReport } from '@/api/generated/WeekReport'
import { Chip } from '@/components/kit/labels'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { formatBytes, formatChange, formatDayRange, formatDuration } from '@/lib/format'

import { InsightList } from './insight-list'
import { useInsights } from './use-insights'

const WEEK_SECONDS = 7 * 86_400

/** The last seven whole days: what this PC and the home used, who joined, and what is worth a look. */
export function YourWeek() {
  const insights = useInsights()

  return (
    <Section aria-label="Your week">
      <SectionHeader
        title="Your week"
        hint={
          insights.isSuccess
            ? `${formatDayRange(insights.data.week.from, insights.data.week.to)}, compared with the 7 before.`
            : 'The 7 whole days before today, compared with the 7 before.'
        }
      >
        <Chip tone="news">Weekly summary</Chip>
      </SectionHeader>

      {insights.isPending ? <LoadingRows count={2} /> : null}
      {insights.isError ? (
        <ErrorState message={insights.error.message} onRetry={() => void insights.refetch()} />
      ) : null}
      {insights.isSuccess ? (
        <>
          <WeekTiles week={insights.data.week} />
          <InsightList bare items={insights.data.items} />
        </>
      ) : null}
    </Section>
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

function WeekTiles({ week }: { week: WeekReport }) {
  const watched = week.thisWeek.watchedSeconds
  const pc = week.thisWeek.thisPc
  const home = week.thisWeek.home

  if (watched === 0) {
    return (
      <div className="rounded-2xl bg-surface2 px-[18px] py-4">
        <p className="font-semibold">Your week fills in while SpiderRed runs.</p>
        <p className="mt-1 text-sm text-muted-foreground">
          Come back after it has watched a full day. Today is not counted until it is over.
        </p>
      </div>
    )
  }

  const joined = week.newDevices.join(', ')
  return (
    <div className="grid gap-3.5 sm:grid-cols-2 lg:grid-cols-4">
      <WeekTile
        label="This PC"
        value={
          pc.measuredSeconds > 0 ? formatBytes(pc.receivedBytes + pc.sentBytes) : 'Not measured'
        }
      >
        {pc.measuredSeconds > 0
          ? `Downloaded ${formatBytes(pc.receivedBytes)} · Uploaded ${formatBytes(pc.sentBytes)}. ${comparisonText(week.comparison)}`
          : "SpiderRed could not count this PC's data. To count it, the background helper has to be running."}
      </WeekTile>
      <WeekTile
        label="Whole home"
        value={
          home.measuredSeconds > 0
            ? formatBytes(home.receivedBytes + home.sentBytes)
            : 'Not measured'
        }
      >
        {home.measuredSeconds > 0
          ? 'Counted by your router.'
          : 'Needs a router that shares its counts, and Search my network turned on.'}
      </WeekTile>
      <WeekTile label="New devices" value={String(week.newDeviceCount)}>
        {week.newDeviceCount > 0
          ? `${joined}${week.newDeviceCount > week.newDevices.length ? ' and more' : ''}`
          : 'No new devices joined.'}
      </WeekTile>
      <WeekTile
        label="SpiderRed was running"
        value={`${String(Math.min(100, Math.round((watched / WEEK_SECONDS) * 100)))}%`}
      >
        {`Watched for ${formatDuration(watched)} of 7 days.`}
      </WeekTile>
    </div>
  )
}

function WeekTile({
  label,
  value,
  children,
}: {
  label: string
  value: string
  children: ReactNode
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="flex flex-col gap-1 rounded-2xl bg-surface2 px-[18px] py-4"
    >
      <p className="text-[13px] text-muted-foreground">{label}</p>
      <p className="text-[24px] leading-tight font-semibold tracking-tight tabular-nums">{value}</p>
      <p className="text-[13px] leading-snug text-text2">{children}</p>
    </div>
  )
}
