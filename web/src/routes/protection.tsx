import { createFileRoute, redirect } from '@tanstack/react-router'

// The old address of the page that is now Blocking.
export const Route = createFileRoute('/protection')({
  beforeLoad: () => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/blocking', replace: true })
  },
})
