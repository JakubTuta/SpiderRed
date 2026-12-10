import { createFileRoute, Outlet } from '@tanstack/react-router'

import { UsageLayout } from '@/features/usage/usage-layout'

export const Route = createFileRoute('/usage')({
  component: Usage,
})

function Usage() {
  return (
    <UsageLayout>
      <Outlet />
    </UsageLayout>
  )
}
