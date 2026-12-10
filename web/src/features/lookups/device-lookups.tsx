import { useId, useState } from 'react'

import type { DeviceLookupList } from '@/api/generated/DeviceLookupList'
import type { DeviceLookups } from '@/api/generated/DeviceLookups'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { AboutPopover } from '@/features/directory/about-popover'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { BlockWebsitesDialog } from '@/features/blocking/block-websites-dialog'
import { kindIcons } from '@/features/devices/device-kind'
import { availableRanges, fitRange, parseRange, rangePhrase } from '@/features/history/ranges'
import { useSettings } from '@/features/settings/use-settings'
import { formatDuration, plural } from '@/lib/format'

import { useDeviceLookups, useLookupDevices } from './use-lookups'

/** How many website names a group shows. The server sends up to twenty. */
const SHOWN_NAMES = 3

/** What each device looked up, over the last day, week, month or year. */
export function DeviceLookupsCard() {
  const settings = useSettings()
  const [wanted, setWanted] = useState<HistoryRange>('day')

  return (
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
  const titleId = useId()
  const devices = useLookupDevices(range)

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>What devices looked up</span>
          <HelpTip label="What does SpiderRed keep?">
            SpiderRed keeps how often each device asked for each website name. It does not keep
            when, and it never keeps what the device did on the website. Delete history, under Usage
            and Past, removes all of it.
          </HelpTip>
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          Tell the people you live with that SpiderRed keeps this, for as long as you choose in
          Settings.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        <ToggleGroup
          type="single"
          variant="outline"
          value={range}
          aria-label="How far back to look at lookups"
          onValueChange={(value) => {
            // Clicking the choice that is already picked sends an empty value. Keep the choice.
            if (value !== '') onRangeChange(parseRange(value))
          }}
        >
          {choices.map((choice) => (
            <ToggleGroupItem key={choice.value} value={choice.value}>
              {choice.label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <Query result={devices}>{(list) => <DeviceRows list={list} range={range} />}</Query>
      </CardContent>
    </Card>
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
    <div className="space-y-3">
      <ul className="space-y-3">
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
  const Icon = kindIcons[device.kind]
  const listId = useId()

  return (
    <div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="flex items-center gap-2 font-medium">
          <Icon className="size-4 text-muted-foreground" aria-hidden="true" />
          {device.name}
        </span>
        <span className="flex items-center gap-3">
          <span className="text-sm tabular-nums">{plural(device.lookups, 'lookup')}</span>
          <Button
            variant="outline"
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
    <div className="mt-2 border-l-2 pl-3">
      <Query result={names}>
        {(list) =>
          list.items.length === 0 ? (
            <p className="text-sm text-muted-foreground">No names were saved for this device.</p>
          ) : (
            <>
              <ol className="space-y-2">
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
                        <span className="text-sm tabular-nums">
                          {plural(item.lookups, 'lookup')}
                          {item.blocked > 0 ? `, ${item.blocked} blocked` : ''}
                        </span>
                        <BlockWebsitesDialog
                          names={[item.name]}
                          device={{ id: deviceId, name }}
                          ariaLabel={`Block ${item.name} for ${name}`}
                        />
                      </span>
                    </div>
                    {item.includes.length > 0 ? (
                      <p className="mt-0.5 text-xs break-all text-muted-foreground">
                        Also counts: {item.includes.slice(0, SHOWN_NAMES).join(', ')}
                        {item.includes.length > SHOWN_NAMES ? ' and more' : ''}
                      </p>
                    ) : null}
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
