import { createFileRoute } from '@tanstack/react-router'

import { YourWeek } from '@/features/insights/your-week'
import { NetworkOverview } from '@/features/network/network-overview'

export const Route = createFileRoute('/')({
  component: Overview,
})

function Overview() {
  return (
    <div className="space-y-10">
      <YourWeek />
      <NetworkOverview />
    </div>
  )
}
