import { createFileRoute } from '@tanstack/react-router'

import { DevicesPage } from '@/features/devices/devices-page'
import { parseDevicesSearch } from '@/features/devices/search-params'

export const Route = createFileRoute('/devices/')({
  validateSearch: parseDevicesSearch,
  component: DevicesPage,
})
