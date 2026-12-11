import { createFileRoute } from '@tanstack/react-router'

import { DeviceDetailPage } from '@/features/devices/device-detail-page'
import { parseDeviceSearch } from '@/features/devices/search-params'

export const Route = createFileRoute('/devices/$id')({
  validateSearch: parseDeviceSearch,
  component: DeviceRoute,
})

function DeviceRoute() {
  const { id } = Route.useParams()
  return <DeviceDetailPage id={id} />
}
