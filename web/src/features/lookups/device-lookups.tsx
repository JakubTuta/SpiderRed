import { useId, useState } from 'react'

import type { DeviceLookupList } from '@/api/generated/DeviceLookupList'
import type { DeviceLookups } from '@/api/generated/DeviceLookups'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { Button } from '@/components/kit/button'
import { Segmented } from '@/components/kit/controls'
import { Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { RuleButton } from '@/features/blocking/rule-button'
import { AboutPopover } from '@/features/directory/about-popover'
import { AlsoCounts } from '@/features/directory/also-counts'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { availableRanges, fitRange, parseRange, rangePhrase } from '@/features/history/ranges'
import { useSettings } from '@/features/settings/use-settings'
import { formatDuration, plural } from '@/lib/format'

import { useDeviceLookups, useLookupDevices } from './use-lookups'

/** What each device looked up, over the last day, week, month or year. */
export function DeviceLookupsCard() {
  const settings = useSettings()
  const [wanted, setWanted] = useState<HistoryRange>('day')

  return (
    <Section aria-label="What devices looked up">
      <Query result={settings}>
        {(saved) => (
          <LookupDevices
            range={fitRange(wanted, saved.historyDays)}
            onRangeChange={setWanted}
            // Names are kept by the hour and the day, so there is no range of minutes.
            choices={availableRanges(saved.historyDays)
              .filter((choice) => choice.value !== 'hour')
              .map((choice) => ({ value: choice.value, label: choice.label }))}
          />
        )}
      </Query>
    </Section>
  )
}

function LookupDevices({
  range,
  onRangeChange,
  choices,
}: {
  range: HistoryRange
  onRangeChange: (range: HistoryRange) => void
  choices: { value: HistoryRange; label: string }[]
}) {
  const devices = useLookupDevices(range)

  return (
    <>
      <SectionHeader
        title="What devices looked up"
        hint="SpiderRed keeps how often each device asked for each website name. It does not keep when, and it never keeps what the device did on the website. Tell the people you live with that SpiderRed keeps this."
      >
        <Segmented
          label="How far back to look at lookups"
          value={range}
          options={choices}
          onChange={(value) => {
            onRangeChange(parseRange(value))
          }}
        />
      </SectionHeader>
      <Query result={devices}>{(list) => <DeviceRows list={list} range={range} />}</Query>
    </>
  )
}

function DeviceRows({ list, range }: { list: DeviceLookupList; range: HistoryRange }) {
  const named = list.items.reduce((sum, item) => sum + item.lookups, 0)
  const others = Math.max(0, list.totalLookups - named)

  if (list.items.length === 0 && list.totalLookups === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        No lookups were saved {rangePhrase(range)} yet. They show up here a minute after a device
        asks.
      </p>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <ul className="flex flex-col gap-4">
        {list.items.map((device) => (
          <li key={device.deviceId}>
            <DeviceRow device={device} range={range} />
          </li>
        ))}
      </ul>
      {others > 0 ? (
        <p className="text-sm text-muted-foreground">
          {plural(others, 'more lookup')} came from this PC, your router, or an address SpiderRed
          could not match to a device.
        </p>
      ) : null}
      <p className="text-xs text-muted-foreground">
        The home name server was on for {formatDuration(list.measuredSeconds)} {rangePhrase(range)}.
        Times when it was off are not counted as quiet.
      </p>
    </div>
  )
}

function DeviceRow({ device, range }: { device: DeviceLookups; range: HistoryRange }) {
  const [open, setOpen] = useState(false)
  const listId = useId()

  return (
    <div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="font-semibold">{device.name}</span>
        <span className="flex items-center gap-3">
          <span className="text-sm text-text2 tabular-nums">
            {plural(device.lookups, 'lookup')}
          </span>
          <Button
            size="sm"
            aria-expanded={open}
            aria-controls={listId}
            aria-label={`${open ? 'Hide' : 'Show'} names looked up by ${device.name}`}
            onClick={() => {
              setOpen(!open)
            }}
          >
            {open ? 'Hide names' : 'Show names'}
          </Button>
        </span>
      </div>
      <div id={listId}>
        {open ? <DeviceNames deviceId={device.deviceId} name={device.name} range={range} /> : null}
      </div>
    </div>
  )
}

/** The names one device asked for most often, each with a button to block it for that device. */
export function DeviceNames({
  deviceId,
  name,
  range,
}: {
  deviceId: number
  name: string
  range: HistoryRange
}) {
  const names = useDeviceLookups(deviceId, range, true)

  return (
    <div className="mt-3 border-l-2 border-border2 pl-4">
      <Query result={names}>
        {(list) =>
          list.items.length === 0 ? (
            <p className="text-sm text-muted-foreground">No names were saved for this device.</p>
          ) : (
            <>
              <ol className="flex flex-col gap-2.5">
                {list.items.map((item) => (
                  <li key={item.name}>
                    <div className="flex items-baseline justify-between gap-3">
                      <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
                        <span className="font-medium break-all">
                          {displayTitle(item.name, item.about)}
                        </span>
                        {showsOriginalName(item.name, item.about) ? (
                          <span className="text-sm break-all text-muted-foreground">
                            {item.name}
                          </span>
                        ) : null}
                        {item.about ? (
                          <AboutPopover name={item.name} about={item.about} kind="website" />
                        ) : null}
                      </span>
                      <span className="flex shrink-0 items-center gap-2">
                        <span className="text-sm text-text2 tabular-nums">
                          {plural(item.lookups, 'lookup')}
                          {item.blocked > 0 ? `, ${item.blocked} blocked` : ''}
                        </span>
                        <RuleButton
                          preset={{
                            kind: 'websites',
                            names: item.includes.length > 0 ? item.includes : [item.name],
                            deviceId,
                          }}
                          label="Block…"
                          ariaLabel={`Block ${item.name} for ${name}`}
                        />
                      </span>
                    </div>
                    <AlsoCounts names={item.includes} className="mt-0.5" />
                  </li>
                ))}
              </ol>
              {list.otherLookups > 0 ? (
                <p className="mt-2 text-sm text-muted-foreground">
                  {plural(list.otherLookups, 'more lookup')} for names that are asked for less
                  often.
                </p>
              ) : null}
            </>
          )
        }
      </Query>
    </div>
  )
}
