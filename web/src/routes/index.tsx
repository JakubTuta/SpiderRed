import { createFileRoute } from '@tanstack/react-router'

import { NetworkOverview } from '@/features/network/network-overview'

export const Route = createFileRoute('/')({
  component: NetworkOverview,
})
