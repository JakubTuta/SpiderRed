import { createFileRoute, redirect } from '@tanstack/react-router'

// The old Usage, Now view: it is Programs.
export const Route = createFileRoute('/usage/')({
  beforeLoad: () => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/programs', replace: true })
  },
})
