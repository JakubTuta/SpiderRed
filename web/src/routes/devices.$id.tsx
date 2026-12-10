import { createFileRoute } from '@tanstack/react-router'

import { DeviceDetailPage } from '@/features/devices/device-detail-page'

export const Route = createFileRoute('/devices/$id')({
  component: DeviceRoute,
})

function DeviceRoute() {
  const { id } = Route.useParams()
  return <DeviceDetailPage id={id} />
}
