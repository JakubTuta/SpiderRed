import { createFileRoute, redirect } from '@tanstack/react-router'

// The old address of the page that is now Protection.
export const Route = createFileRoute('/blocking')({
  beforeLoad: () => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/protection', replace: true })
  },
})
