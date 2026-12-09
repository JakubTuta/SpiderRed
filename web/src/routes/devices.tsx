import { createFileRoute } from '@tanstack/react-router'

import { DeviceList } from '@/features/devices/device-list'
import { OtherNetworkNotice } from '@/features/network/other-network-notice'
import { SearchHint } from '@/features/settings/search-hint'

export const Route = createFileRoute('/devices')({
  component: DevicesPage,
})

function DevicesPage() {
  return (
    <div className="space-y-4">
      <SearchHint />
      <OtherNetworkNotice />
      <DeviceList />
    </div>
  )
}
