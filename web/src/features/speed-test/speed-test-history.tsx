import { useId } from 'react'

import type { SpeedTestList } from '@/api/generated/SpeedTestList'
import { HelpTip } from '@/components/layout/help-tip'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { formatMilliseconds } from '@/features/quality/quality-text'
import { formatDateTime } from '@/lib/format'

import { formatMegabits } from './speed-test-text'

/** The speed tests that were run before, newest first. */
export function SpeedTestHistory({ list }: { list: SpeedTestList }) {
  const titleId = useId()
  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>Speed tests</span>
          <HelpTip label="About: Speed tests">
            The tests you ran with the Test my speed button on the Home page. They are kept as long
            as the rest of your history.
          </HelpTip>
        </CardTitle>
      </CardHeader>
      <CardContent>
        {list.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            You have not run a speed test yet. Press Test my speed on the Home page.
          </p>
        ) : (
          <ul className="divide-y text-sm">
            {list.items.map((test) => (
              <li
                key={test.at}
                className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2"
              >
                <span className="font-medium">{formatDateTime(test.at)}</span>
                <span className="text-muted-foreground">
                  Download {formatMegabits(test.downloadMbps)} · Upload{' '}
                  {formatMegabits(test.uploadMbps)} · Delay {formatMilliseconds(test.latencyMs)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  )
}
