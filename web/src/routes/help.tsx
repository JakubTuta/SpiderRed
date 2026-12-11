import { createFileRoute, redirect } from '@tanstack/react-router'

// The old address of the page that is now Learn. A word to jump to (`#word-cdn`) goes along.
export const Route = createFileRoute('/help')({
  beforeLoad: ({ location }) => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- how the router redirects
    throw redirect({ to: '/learn', hash: location.hash || undefined, replace: true })
  },
})
