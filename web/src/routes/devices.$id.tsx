import { createFileRoute } from '@tanstack/react-router'

import { DevicePage } from '@/features/devices/device-page'
import { parseDeviceSearch } from '@/features/devices/search-params'

export const Route = createFileRoute('/devices/$id')({
  validateSearch: parseDeviceSearch,
  component: DeviceRoute,
})

function DeviceRoute() {
  const { id } = Route.useParams()
  return <DevicePage id={id} />
}
