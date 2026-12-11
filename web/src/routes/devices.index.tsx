import { createFileRoute } from '@tanstack/react-router'

import { DeviceList } from '@/features/devices/device-list'
import { parseDevicesSearch } from '@/features/devices/search-params'

export const Route = createFileRoute('/devices/')({
  validateSearch: parseDevicesSearch,
  component: DeviceList,
})
