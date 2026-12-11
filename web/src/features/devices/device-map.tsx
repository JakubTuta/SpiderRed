import type { MapNode } from './map-layout'

import { Icon } from '@/components/kit/icon'
import { Legend, LegendItem } from '@/components/kit/charts'
import { timeAgo } from '@/lib/format'
import { cn } from '@/lib/utils'

import { kindIconNames, kindLabels } from './device-kind'

/** The sentence a screen reader hears for one dot. */
function nodeLabel(node: MapNode): string {
  if (node.type === 'more') return `${String(node.hidden)} more devices. Show them in the list.`
  if (node.type === 'group') {
    const online = node.devices.filter((device) => device.online).length
    const maybe = node.reason === 'maybeOne' ? ', maybe the same device' : ''
    return `${node.label}, ${String(node.devices.length)} devices${maybe}, ${String(online)} online`
  }
  const device = node.devices[0]
  const kind = device?.isRouter
    ? 'router'
    : device?.isThisPc
      ? 'computer'
      : node.kind === 'unknown'
        ? 'device'
        : kindLabels[node.kind]
  const state = device?.online === true ? 'online' : 'away'
  return `${node.label}, ${kind}, ${state}${node.isNew ? ', new' : ''}`
}

/** The small grey line under a name. */
function nodeNote(node: MapNode, now: Date): string | null {
  if (node.type === 'more') return 'Open the list'
  if (node.type === 'group') {
    return node.reason === 'maybeOne' ? `Maybe one ${kindLabels[node.kind]}` : null
  }
  const device = node.devices[0]
  if (device === undefined || node.type === 'router') return null
  if (!device.online) return `Away · ${timeAgo(device.lastSeen, now)}`
  return node.link === 'unknown' && node.isNew ? 'Link unknown' : null
}

/**
 * The network as a picture: the router in the middle, devices joined by cable close to it, and
 * the rest around. A line is drawn only where the router says how a device is joined.
 */
export function DeviceMap({
  nodes,
  selectedKey,
  now,
  onSelect,
  onShowList,
}: {
  nodes: readonly MapNode[]
  selectedKey: string | null
  now: Date
  onSelect: (node: MapNode) => void
  onShowList: () => void
}) {
  const hasSelection = selectedKey !== null
  const center = nodes.find((node) => node.type === 'router')

  return (
    <div>
      <div className="relative mx-auto aspect-[1.1] w-full max-w-[640px] min-w-[420px]">
        <svg
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          aria-hidden="true"
          className="absolute inset-0 size-full"
        >
          <ellipse
            cx="50"
            cy="50"
            rx="39"
            ry="36"
            className="fill-none stroke-border2"
            strokeWidth="1"
            vectorEffect="non-scaling-stroke"
          />
          <ellipse
            cx="50"
            cy="50"
            rx="20"
            ry="18"
            className="fill-none stroke-border2"
            strokeWidth="1"
            vectorEffect="non-scaling-stroke"
          />
          {center === undefined
            ? null
            : nodes
                .filter((node) => node.link !== 'unknown' && node.type !== 'router')
                .map((node) => (
                  <line
                    key={node.key}
                    x1={center.x}
                    y1={center.y}
                    x2={node.x}
                    y2={node.y}
                    strokeWidth={node.key === selectedKey ? 2 : 1.5}
                    strokeLinecap="round"
                    strokeDasharray={node.link === 'wifi' ? '1 5' : undefined}
                    vectorEffect="non-scaling-stroke"
                    className={node.key === selectedKey ? 'stroke-brand-text' : 'stroke-hatch'}
                  />
                ))}
        </svg>
        {nodes.map((node) => (
          <MapDot
            key={node.key}
            node={node}
            now={now}
            selected={node.key === selectedKey}
            dimmed={hasSelection && node.key !== selectedKey}
            onClick={() => {
              if (node.type === 'more') onShowList()
              else onSelect(node)
            }}
          />
        ))}
      </div>
      <div className="mt-4 flex flex-col gap-1.5">
        <Legend>
          <LegendItem swatch={<span className="inline-block h-0 w-4 border-t-2 border-hatch" />}>
            Cable
          </LegendItem>
          <LegendItem
            swatch={<span className="inline-block h-0 w-4 border-t-2 border-dotted border-hatch" />}
          >
            Wi-Fi
          </LegendItem>
          <LegendItem
            swatch={
              <span className="inline-block size-3.5 rounded-full border-[1.5px] border-dashed border-muted-foreground" />
            }
          >
            Away (not seen for 10 minutes)
          </LegendItem>
          <LegendItem
            swatch={<span className="inline-block size-3.5 rounded-full border-2 border-new" />}
          >
            New
          </LegendItem>
        </Legend>
        <p className="text-[13px] text-muted-foreground">
          No line: we can&apos;t tell how it connects.
        </p>
      </div>
    </div>
  )
}

function MapDot({
  node,
  now,
  selected,
  dimmed,
  onClick,
}: {
  node: MapNode
  now: Date
  selected: boolean
  dimmed: boolean
  onClick: () => void
}) {
  const note = nodeNote(node, now)
  const away = node.type !== 'router' && node.type !== 'more' && !node.online
  const iconName = node.type === 'more' ? 'plus' : kindIconNames[node.kind]
  const big = node.type === 'router'
  return (
    <button
      type="button"
      aria-pressed={node.type === 'more' ? undefined : selected}
      aria-label={nodeLabel(node)}
      onClick={onClick}
      style={{ left: `${String(node.x)}%`, top: `${String(node.y)}%` }}
      className={cn(
        'group absolute flex w-[120px] -translate-x-1/2 -translate-y-1/2 flex-col items-center gap-1 rounded-2xl text-center transition-opacity',
        dimmed && 'opacity-50 hover:opacity-90 focus-visible:opacity-100',
      )}
    >
      <span className="relative">
        {node.isNew ? (
          <span className="absolute -top-2.5 left-1/2 z-10 -translate-x-1/2 rounded-full bg-new px-2 text-[11px] leading-[16px] font-bold text-on-new">
            New
          </span>
        ) : null}
        <span
          aria-hidden="true"
          className={cn(
            'flex items-center justify-center rounded-full border-2 bg-surface2 text-text2 transition-shadow group-hover:shadow-[0_0_0_4px_var(--hover)]',
            big ? 'size-14 border-brand-text bg-brand-tint text-brand-text' : 'size-12',
            node.type === 'device' && !big && 'border-transparent',
            node.type === 'device' && node.isNew && 'border-new bg-surface',
            away && 'border-dashed border-muted-foreground bg-transparent',
            node.type === 'more' && 'border-dashed border-muted-foreground bg-transparent',
            selected &&
              'border-brand-text bg-brand-tint text-brand-text shadow-[0_0_0_5px_var(--brand-tint)]',
          )}
        >
          <Icon name={iconName} size={big ? 28 : 24} />
        </span>
        {node.type === 'group' ? (
          <span
            aria-hidden="true"
            className="absolute -top-1 -right-2 min-w-5 rounded-full bg-muted-foreground px-1.5 text-center text-[11px] leading-5 font-bold text-surface"
          >
            {node.devices.length}
          </span>
        ) : null}
      </span>
      <span
        className={cn(
          'max-w-full text-[13px] leading-tight font-medium break-words',
          selected && 'font-semibold',
        )}
      >
        {node.label}
      </span>
      {note ? (
        <span className="-mt-0.5 max-w-full text-xs leading-tight text-muted-foreground">
          {note}
        </span>
      ) : null}
    </button>
  )
}
