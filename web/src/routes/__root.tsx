import { createRootRoute, Outlet } from '@tanstack/react-router'

import { useLiveUpdates } from '@/api/events'
import { AppShell } from '@/components/layout/app-shell'
import { NotFound, RouteError } from '@/components/layout/route-errors'
import { FirstRunWelcome } from '@/features/onboarding/first-run-welcome'

export const Route = createRootRoute({
  component: RootLayout,
  errorComponent: RouteError,
  notFoundComponent: NotFound,
})

function RootLayout() {
  const live = useLiveUpdates()
  return (
    <AppShell live={live}>
      <Outlet />
      <FirstRunWelcome />
    </AppShell>
  )
}
