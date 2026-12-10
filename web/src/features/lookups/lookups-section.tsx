import { CoverageCard } from './coverage-card'
import { DeviceLookupsCard } from './device-lookups'
import { useLookupSensor } from './use-lookups'

/** Which devices at home look up which names, when this PC is their name server (ADR-027). */
export function LookupsSection() {
  const sensor = useLookupSensor()
  if (!sensor.isSuccess || sensor.data.state === 'off') return null

  return (
    <>
      <CoverageCard coverage={sensor.data.coverage} />
      <DeviceLookupsCard />
    </>
  )
}
