import { createFileRoute } from '@tanstack/react-router'

import { YourWeek } from '@/features/insights/your-week'
import { NetworkOverview } from '@/features/network/network-overview'

export const Route = createFileRoute('/')({
  component: Home,
})

function Home() {
  return (
    <div className="space-y-10">
      <NetworkOverview />
      <YourWeek />
    </div>
  )
}
