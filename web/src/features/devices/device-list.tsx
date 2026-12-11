import type { Device } from '@/api/generated/Device'
import type { Rule } from '@/api/generated/Rule'
import { Chip, Tile } from '@/components/kit/labels'
import { SearchField, Segmented } from '@/components/kit/controls'
import { EmptyState } from '@/components/kit/states'
import { deviceRuleBadge } from '@/features/blocking/rule-text'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { timeAgo } from '@/lib/format'
import { cn } from '@/lib/utils'

import { kindIconNames } from './device-kind'
import { connectionText, kindAndMaker } from './device-text'
import { deviceRuleOf } from './device-rule'
import { filterDevices } from './filter-devices'
import { isNewDevice } from './new-devices'
import type { DevicesFilter } from './search-params'

const FILTER_OPTIONS = [
  { value: 'all', label: 'All' },
  { value: 'online', label: 'Online' },
  { value: 'away', label: 'Away' },
  { value: 'new', label: 'New' },
] as const satisfies readonly { value: DevicesFilter; label: string }[]

/** Search, the four choices (All, Online, Away, New) and one row for every device that fits. */
export function DeviceRows({
  devices,
  filter,
  onFilter,
  search,
  onSearch,
  selectedId,
  now,
  onSelect,
}: {
  devices: readonly Device[]
  filter: DevicesFilter
  onFilter: (filter: DevicesFilter) => void
  search: string
  onSearch: (search: string) => void
  selectedId: number | null
  now: Date
  onSelect: (device: Device) => void
}) {
  const rules = useRules()
  const blocking = useBlocking()
  const shown = filterDevices(devices, { search, show: filter, now })

  return (
    <div className="flex flex-col gap-3.5">
      <div className="flex flex-wrap items-center gap-3">
        <SearchField
          label="Search devices"
          placeholder="Find by name, maker or kind"
          className="min-w-[220px] flex-1"
          value={search}
          onChange={(event) => {
            onSearch(event.target.value)
          }}
        />
        <Segmented label="Show" value={filter} onChange={onFilter} options={FILTER_OPTIONS} />
      </div>
      {shown.length === 0 ? (
        <EmptyState title="No device matches">
          Try a shorter word, or choose All to see everything.
        </EmptyState>
      ) : (
        <ul className="flex flex-col">
          {shown.map((device) => (
            <li key={device.id}>
              <DeviceRow
                device={device}
                rule={deviceRuleOf(rules.data, device.id)}
                blockingState={blocking.data}
                selected={device.id === selectedId}
                now={now}
                onSelect={() => {
                  onSelect(device)
                }}
              />
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

function DeviceRow({
  device,
  rule,
  blockingState,
  selected,
  now,
  onSelect,
}: {
  device: Device
  rule: Rule | null
  blockingState: Parameters<typeof deviceRuleBadge>[1]
  selected: boolean
  now: Date
  onSelect: () => void
}) {
  const badge = rule === null ? null : deviceRuleBadge(rule, blockingState)
  return (
    <button
      type="button"
      aria-pressed={selected}
      aria-label={`${device.name}, ${device.online ? 'online' : 'away'}`}
      onClick={onSelect}
      className={cn(
        'grid w-full grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-4 gap-y-1 rounded-2xl px-3 py-3 text-left hover:bg-hover sm:grid-cols-[auto_minmax(0,1.2fr)_minmax(0,1fr)_auto]',
        selected && 'bg-brand-tint',
      )}
    >
      <Tile icon={kindIconNames[device.kind]} size={44} />
      <span className="min-w-0">
        <span className="flex flex-wrap items-center gap-2">
          <span className="font-semibold break-words">{device.name}</span>
          {isNewDevice(device, now) ? <Chip tone="new">New</Chip> : null}
          {badge === null ? null : (
            <Chip tone={badge.solid ? 'warn' : 'neutral'} icon={badge.solid ? 'ban' : undefined}>
              {badge.text}
            </Chip>
          )}
        </span>
        <span className="block text-[13px] text-muted-foreground">{kindAndMaker(device)}</span>
      </span>
      <span className="hidden text-sm text-text2 sm:block">
        {device.isRouter ? 'The middle of your network' : connectionText(device)}
      </span>
      <span>
        {device.online ? (
          <Chip tone="good" icon="check">
            Online
          </Chip>
        ) : (
          <Chip>Away, {timeAgo(device.lastSeen, now)}</Chip>
        )}
      </span>
    </button>
  )
}
