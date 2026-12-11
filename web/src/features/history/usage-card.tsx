import { useState } from 'react'

import type { UsageHistory } from '@/api/generated/UsageHistory'
import { BucketBars, Legend, LegendItem, Swatch } from '@/components/kit/charts'
import { Segmented } from '@/components/kit/controls'
import { Notice } from '@/components/kit/messages'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { formatBytes, formatDuration } from '@/lib/format'

import { rangePhrase, rangeTitle } from './ranges'
import { axisLabels, usageView, type UsageScope } from './usage-view'

const SCOPES = [
  { value: 'pc', label: 'This PC' },
  { value: 'home', label: 'Whole home' },
] as const

const UNAVAILABLE: Record<UsageScope, string> = {
  pc: "We could not measure this PC. To count what this PC uses, SpiderRed's background helper has to be running.",
  home: 'We could not measure the whole home. Turn on Search my network on the Devices page. Not every router shares its counts, and nothing is wrong if yours does not.',
}

/**
 * How much data moved over the range, as bars. Striped bars were not measured, which is not zero.
 * With `only`, the card shows that scope and has no switch.
 */
export function UsageCard({ history, only }: { history: UsageHistory; only?: UsageScope }) {
  const [choice, setScope] = useState<UsageScope>('pc')
  const scope = only ?? choice
  const view = usageView(history.items, history.resolution, scope)
  const who = scope === 'pc' ? 'This PC' : 'The whole home'
  const gaps = view.measuredSeconds < view.totalSeconds

  return (
    <Section aria-label="Data used">
      <SectionHeader
        title={rangeTitle(history.range)}
        hint={
          view.measuredSeconds === 0
            ? undefined
            : `${who} downloaded ${formatBytes(view.receivedBytes)} and uploaded ${formatBytes(view.sentBytes)} ${rangePhrase(history.range)}.`
        }
      >
        <div className="flex flex-col items-end gap-2">
          {only === undefined ? (
            <Segmented label="Whose data" value={scope} onChange={setScope} options={SCOPES} />
          ) : null}
          {view.measuredSeconds > 0 ? (
            <p className="text-[13px] text-muted-foreground">
              Measured {formatDuration(view.measuredSeconds)} of {formatDuration(view.totalSeconds)}
            </p>
          ) : null}
        </div>
      </SectionHeader>

      {view.measuredSeconds === 0 ? (
        <Notice tone="neutral">{UNAVAILABLE[scope]}</Notice>
      ) : (
        <>
          <div>
            <BucketBars
              buckets={view.buckets}
              ariaLabel={`${who} downloaded ${formatBytes(view.receivedBytes)} ${rangePhrase(history.range)}. Striped bars were not measured.`}
            />
            <div
              aria-hidden="true"
              className="mt-2 flex justify-between text-[13px] text-muted-foreground"
            >
              {axisLabels(
                history.items.map((bucket) => bucket.start),
                history.range,
              ).map((label, index) => (
                <span key={index}>{label}</span>
              ))}
            </div>
          </div>
          <Legend>
            <LegendItem swatch={<Swatch className="bg-chart" />}>
              Downloaded by {scope === 'pc' ? 'this PC' : 'the whole home'}
            </LegendItem>
            {gaps ? (
              <LegendItem swatch={<Swatch className="border border-border2 hatch-fine" />}>
                Not measured: SpiderRed wasn&apos;t running or could not read it
              </LegendItem>
            ) : null}
          </Legend>
          {gaps ? (
            <Notice tone="neutral">
              Striped times were not measured. They are not quiet times, so a quiet-looking stretch
              is never mistaken for a quiet network.
            </Notice>
          ) : null}
        </>
      )}
    </Section>
  )
}
