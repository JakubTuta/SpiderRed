import { createFileRoute, Outlet } from '@tanstack/react-router'

// The old Usage page. Both of its views now redirect (see `usage.index.tsx` and `usage.past.tsx`).
export const Route = createFileRoute('/usage')({
  component: Outlet,
})
