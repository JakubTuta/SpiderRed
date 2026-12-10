import { createFileRoute } from '@tanstack/react-router'

import { DeviceList } from '@/features/devices/device-list'

export const Route = createFileRoute('/devices/')({
  component: DeviceList,
})
