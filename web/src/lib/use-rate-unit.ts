import { useSyncExternalStore } from 'react'

import { formatRate } from '@/lib/format'
import { rememberRateUnit, savedRateUnit, type RateUnit } from '@/lib/screen-flags'

const listeners = new Set<() => void>()

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** Saves how speeds are shown and tells every screen that shows one. */
export function chooseRateUnit(unit: RateUnit): void {
  rememberRateUnit(unit)
  listeners.forEach((listener) => {
    listener()
  })
}

/**
 * How speeds are shown, and a function that writes a speed in that unit. A screen that shows a
 * speed calls this hook, so it draws again when the person changes the unit in Settings.
 */
export function useRateUnit(): {
  unit: RateUnit
  rate: (bytesPerSecond: number) => string
  choose: (unit: RateUnit) => void
} {
  const unit = useSyncExternalStore(subscribe, savedRateUnit)
  return {
    unit,
    rate: (bytesPerSecond) => formatRate(bytesPerSecond, unit),
    choose: chooseRateUnit,
  }
}
