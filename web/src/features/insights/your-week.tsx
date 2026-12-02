import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { formatDayRange } from '@/lib/format'

import { InsightList } from './insight-list'
import { useInsights } from './use-insights'
import { WeekCard } from './week-card'

/** The report card at the top of the Overview: the last seven days, and what is worth a look. */
export function YourWeek() {
  const insights = useInsights()

  return (
    <section aria-labelledby="your-week-heading" className="space-y-4">
      <div>
        <h2 id="your-week-heading" className="text-2xl font-semibold tracking-tight">
          Your week
        </h2>
        {insights.isSuccess ? (
          <p className="text-sm text-muted-foreground">
            {formatDayRange(insights.data.week.from, insights.data.week.to)}
          </p>
        ) : null}
      </div>

      {insights.isPending ? <LoadingRows count={2} /> : null}
      {insights.isError ? (
        <ErrorState message={insights.error.message} onRetry={() => void insights.refetch()} />
      ) : null}
      {insights.isSuccess ? (
        <>
          <WeekCard week={insights.data.week} />
          <InsightList items={insights.data.items} />
        </>
      ) : null}
    </section>
  )
}
