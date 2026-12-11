import { useState, type ReactNode } from 'react'

import { cn } from '@/lib/utils'

/*
 * Charts drawn by hand from SVG and divs (ADR-047). Each one says what it shows in an
 * `aria-label`, uses thin marks and never relies on colour alone: a dashed line, stripes and
 * words carry the meaning too. Striped means "not measured", which is not the same as zero.
 */

/** One point of a `LineAreaChart`. `null` means nothing was measured. */
export interface LinePoint {
  at: string
  first: number | null
  second: number | null
}

type Segment = { x: number; y: number }[]

/** Cuts a series into runs without gaps, so an unmeasured point leaves a hole and is not drawn as zero. */
function segments(
  points: readonly LinePoint[],
  pick: (point: LinePoint) => number | null,
  top: number,
): Segment[] {
  const out: Segment[] = []
  let run: Segment = []
  const last = Math.max(points.length - 1, 1)
  points.forEach((point, index) => {
    const value = pick(point)
    if (value === null) {
      if (run.length > 0) out.push(run)
      run = []
      return
    }
    run.push({ x: (index / last) * 300, y: 100 - (Math.min(value, top) / top) * 100 })
  })
  if (run.length > 0) out.push(run)
  return out
}

const line = (run: Segment) =>
  run.map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join(' ')
const area = (run: Segment) =>
  `${line(run)} L${(run.at(-1)?.x ?? 0).toFixed(1)} 100 L${(run[0]?.x ?? 0).toFixed(1)} 100 Z`

/**
 * Two lines over time: the first is solid and filled, the second dashed. Both share one scale.
 * Hover or touch shows the numbers for one moment.
 */
export function LineAreaChart({
  points,
  ariaLabel,
  formatValue,
  formatTime,
  firstLabel,
  secondLabel,
  height = 200,
  axisLabels,
}: {
  points: readonly LinePoint[]
  ariaLabel: string
  formatValue: (value: number) => string
  formatTime: (at: string) => string
  firstLabel: string
  secondLabel: string
  height?: number
  /** Words under the chart, spread from left to right: "10 minutes ago", "Now". */
  axisLabels?: readonly string[]
}) {
  const [hover, setHover] = useState<number | null>(null)
  const peak = Math.max(1, ...points.flatMap((p) => [p.first ?? 0, p.second ?? 0]))
  // A little headroom so the highest point does not touch the top.
  const top = peak * 1.1
  const first = segments(points, (p) => p.first, top)
  const second = segments(points, (p) => p.second, top)
  const shown = hover === null ? undefined : points[hover]

  return (
    <div className="flex gap-3">
      <div
        aria-hidden="true"
        style={{ height }}
        className="flex w-16 shrink-0 flex-col justify-between text-right text-[13px] text-muted-foreground tabular-nums"
      >
        <span>{formatValue(top)}</span>
        <span>{formatValue(top / 2)}</span>
        <span>0</span>
      </div>
      <div className="relative min-w-0 flex-1">
        <svg
          role="img"
          aria-label={ariaLabel}
          viewBox="0 0 300 100"
          preserveAspectRatio="none"
          style={{ height }}
          className="block w-full border-b border-border"
          onPointerMove={(event) => {
            const box = event.currentTarget.getBoundingClientRect()
            if (box.width === 0 || points.length === 0) return
            const ratio = (event.clientX - box.left) / box.width
            setHover(
              Math.max(0, Math.min(points.length - 1, Math.round(ratio * (points.length - 1)))),
            )
          }}
          onPointerLeave={() => {
            setHover(null)
          }}
        >
          <line
            x1="0"
            x2="300"
            y1="50"
            y2="50"
            stroke="var(--line)"
            strokeWidth="1"
            vectorEffect="non-scaling-stroke"
          />
          {first.map((run, index) => (
            <path key={`a${String(index)}`} d={area(run)} style={{ fill: 'var(--chart-fill)' }} />
          ))}
          {first.map((run, index) => (
            <path
              key={`l${String(index)}`}
              d={line(run)}
              fill="none"
              style={{ stroke: 'var(--chart)' }}
              strokeWidth="2"
              strokeLinejoin="round"
              vectorEffect="non-scaling-stroke"
            />
          ))}
          {second.map((run, index) => (
            <path
              key={`u${String(index)}`}
              d={line(run)}
              fill="none"
              style={{ stroke: 'var(--chart2)' }}
              strokeWidth="2"
              strokeDasharray="5 4"
              vectorEffect="non-scaling-stroke"
            />
          ))}
          {hover !== null && points.length > 1 ? (
            <line
              x1={(hover / (points.length - 1)) * 300}
              x2={(hover / (points.length - 1)) * 300}
              y1="0"
              y2="100"
              stroke="var(--muted)"
              strokeWidth="1"
              vectorEffect="non-scaling-stroke"
            />
          ) : null}
        </svg>
        {axisLabels ? (
          <div
            aria-hidden="true"
            className="mt-2 flex justify-between text-[13px] text-muted-foreground"
          >
            {axisLabels.map((label, index) => (
              <span key={index}>{label}</span>
            ))}
          </div>
        ) : null}
        {shown ? (
          <div
            role="presentation"
            className="pointer-events-none absolute top-1 right-1 rounded-xl border border-border bg-surface px-3 py-2 text-[13px] shadow-pop"
          >
            <p className="font-semibold">{formatTime(shown.at)}</p>
            <p className="tabular-nums">
              {firstLabel}: {shown.first === null ? 'not measured' : formatValue(shown.first)}
            </p>
            <p className="tabular-nums">
              {secondLabel}: {shown.second === null ? 'not measured' : formatValue(shown.second)}
            </p>
          </div>
        ) : null}
      </div>
    </div>
  )
}

/** What a bucket of `BucketBars` was. */
export type BucketState = 'ok' | 'notMeasured' | 'notKept'

export interface Bucket {
  /** Height of the bar, 0 to 1 of the tallest. Ignored unless `state` is "ok". */
  ratio: number
  state: BucketState
  /** What a screen reader and a hover title say about this bucket. */
  label: string
}

/** Bars over time. Striped = not measured (not zero). Flat grey = older than what is kept. */
export function BucketBars({
  buckets,
  ariaLabel,
  height = 180,
}: {
  buckets: readonly Bucket[]
  ariaLabel: string
  height?: number
}) {
  return (
    <div
      role="img"
      aria-label={ariaLabel}
      style={{ height }}
      className="flex items-end gap-px border-b border-border"
    >
      {buckets.map((bucket, index) => (
        <div
          key={index}
          title={bucket.label}
          className={cn(
            'flex h-full min-w-0 flex-1 items-end',
            bucket.state === 'notMeasured' && 'hatch-fine opacity-70',
            bucket.state === 'notKept' && 'bg-surface2',
          )}
        >
          {bucket.state === 'ok' ? (
            <div
              className="w-full rounded-t-sm bg-chart"
              style={{ height: `${String(Math.max(2, Math.round(bucket.ratio * 100)))}%` }}
            />
          ) : null}
        </div>
      ))}
    </div>
  )
}

/** Small bars with no axis, for a short run such as the last seven days. */
export function MiniBars({
  values,
  ariaLabel,
  height = 56,
}: {
  values: readonly number[]
  ariaLabel: string
  height?: number
}) {
  const peak = Math.max(1, ...values)
  return (
    <div role="img" aria-label={ariaLabel} style={{ height }} className="flex items-end gap-1">
      {values.map((value, index) => (
        <div
          key={index}
          className="flex-1 rounded-t bg-chart"
          style={{ height: `${String(Math.max(value > 0 ? 6 : 2, (value / peak) * 100))}%` }}
        />
      ))}
    </div>
  )
}

/** One ping. `null` is a ping that got no answer. */
export interface Ping {
  ms: number | null
  label: string
}

/** One thin bar per ping. A lost ping is a full-height striped bar, because it is not a fast one. */
export function PingBars({
  pings,
  ariaLabel,
  height = 44,
}: {
  pings: readonly Ping[]
  ariaLabel: string
  height?: number
}) {
  const slowest = Math.max(1, ...pings.map((p) => p.ms ?? 0))
  return (
    <div role="img" aria-label={ariaLabel} style={{ height }} className="flex items-end gap-0.5">
      {pings.map((ping, index) => (
        <div
          key={index}
          title={ping.label}
          className={cn(
            'min-w-0 flex-1 rounded-sm bg-chart',
            ping.ms === null && 'bg-transparent hatch-fine',
          )}
          style={{
            height:
              ping.ms === null ? '100%' : `${String(Math.max(8, (ping.ms / slowest) * 100))}%`,
          }}
        />
      ))}
    </div>
  )
}

/** What one hour of a `PresenceTrack` was. */
export type PresenceCell = 'home' | 'away' | 'notMeasured' | 'future'

/** A day as one strip: coloured when it was home, striped where nothing was measured. */
export function PresenceTrack({
  cells,
  ariaLabel,
}: {
  cells: readonly PresenceCell[]
  ariaLabel: string
}) {
  const runs: { state: PresenceCell; start: number; length: number }[] = []
  cells.forEach((state, index) => {
    const last = runs.at(-1)
    if (last?.state === state) last.length += 1
    else runs.push({ state, start: index, length: 1 })
  })
  return (
    <div
      role="img"
      aria-label={ariaLabel}
      className="relative h-4 min-w-0 flex-1 overflow-hidden rounded-lg bg-track"
    >
      {runs.map((run) =>
        run.state === 'away' ? null : (
          <div
            key={run.start}
            className={cn(
              'absolute top-0 bottom-0',
              run.state === 'home' && 'bg-chart',
              run.state === 'notMeasured' && 'hatch',
              run.state === 'future' && 'bg-surface',
            )}
            style={{
              left: `${String((run.start / cells.length) * 100)}%`,
              width: `${String((run.length / cells.length) * 100)}%`,
            }}
          />
        ),
      )}
    </div>
  )
}

/** A thin horizontal bar for "this much of the most". */
export function MeterBar({ ratio, ariaLabel }: { ratio: number; ariaLabel?: string }) {
  return (
    <div
      role={ariaLabel ? 'img' : undefined}
      aria-label={ariaLabel}
      aria-hidden={ariaLabel ? undefined : true}
      className="h-2 overflow-hidden rounded-full bg-track"
    >
      <div
        className="h-full rounded-full bg-chart"
        style={{ width: `${String(Math.max(2, Math.min(100, ratio * 100)))}%` }}
      />
    </div>
  )
}

export interface SharePart {
  key: string
  label: string
  ratio: number
  className: string
}

/** One bar cut into parts. Every part is named in a `Legend` next to it. */
export function ShareBar({ parts, ariaLabel }: { parts: readonly SharePart[]; ariaLabel: string }) {
  return (
    <div role="img" aria-label={ariaLabel} className="flex h-4 gap-0.5 overflow-hidden rounded-lg">
      {parts
        .filter((part) => part.ratio > 0)
        .map((part) => (
          <div
            key={part.key}
            title={part.label}
            className={cn('min-w-1', part.className)}
            style={{ flexGrow: part.ratio, flexBasis: 0 }}
          />
        ))}
    </div>
  )
}

/** A small square of colour, or stripes, that names a series in a `Legend`. */
export function Swatch({ className, dashed }: { className?: string; dashed?: boolean }) {
  return dashed ? (
    <span
      aria-hidden="true"
      className="inline-block h-0 w-3.5 border-t-[3px] border-dashed border-chart2"
    />
  ) : (
    <span aria-hidden="true" className={cn('inline-block size-3.5 rounded', className)} />
  )
}

/** The key for a chart: a swatch and a word for each series. */
export function Legend({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 text-[13px] text-muted-foreground">
      {children}
    </div>
  )
}

/** One entry of a `Legend`. */
export function LegendItem({ swatch, children }: { swatch: ReactNode; children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-2">
      {swatch}
      {children}
    </span>
  )
}
