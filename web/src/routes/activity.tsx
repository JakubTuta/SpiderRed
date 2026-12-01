import { createFileRoute } from '@tanstack/react-router'

import { ActivityList } from '@/features/connections/activity-list'

export const Route = createFileRoute('/activity')({
  component: ActivityList,
})
