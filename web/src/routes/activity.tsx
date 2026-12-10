import { createFileRoute, redirect } from '@tanstack/react-router'

// The old address of the page that is now Usage, so a bookmark keeps working.
export const Route = createFileRoute('/activity')({
  beforeLoad: () => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/usage', replace: true })
  },
})
