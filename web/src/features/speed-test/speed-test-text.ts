import type { SpeedTestStep } from '@/api/generated/SpeedTestStep'
import { formatRate } from '@/lib/format'
import type { RateUnit } from '@/lib/screen-flags'

/**
 * A speed measured in megabits per second, as "940 Mbit/s", "94 Mbit/s", "9.4 Mbit/s" or
 * "0.8 Mbit/s". For a person who reads speeds in bytes it is "117 MB/s".
 */
export function formatMegabits(mbps: number, unit: RateUnit = 'bits'): string {
  if (!Number.isFinite(mbps) || mbps < 0) return 'unknown'
  if (unit === 'bytes') return formatRate(mbps * 125_000, 'bytes')
  if (mbps >= 100) return `${Math.round(mbps)} Mbit/s`
  if (mbps >= 10) return `${mbps.toFixed(0)} Mbit/s`
  return `${mbps.toFixed(1)} Mbit/s`
}

/** The three parts of a test, in the order they run. */
export const STEPS: readonly { step: SpeedTestStep; name: string }[] = [
  { step: 'latency', name: 'Delay' },
  { step: 'download', name: 'Download' },
  { step: 'upload', name: 'Upload' },
]

/** What is happening now, in words. */
export function stepSentence(step: SpeedTestStep): string {
  switch (step) {
    case 'latency':
      return 'Checking how quickly the test server answers…'
    case 'download':
      return 'Measuring how fast data comes in…'
    case 'upload':
      return 'Measuring how fast data goes out…'
  }
}

/** Whether a part is finished, running now, or waiting, given the part that runs now. */
export function stepState(step: SpeedTestStep, now: SpeedTestStep): 'done' | 'now' | 'waiting' {
  const order = STEPS.map((entry) => entry.step)
  const at = order.indexOf(step)
  const current = order.indexOf(now)
  if (at < current) return 'done'
  return at === current ? 'now' : 'waiting'
}
