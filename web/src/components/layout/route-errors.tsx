import { Link } from '@tanstack/react-router'

import { ErrorState } from '@/components/layout/state-views'

/** Shown when a page crashes. Never shows technical details to the user. */
export function RouteError({ reset }: { reset: () => void }) {
  return (
    <div className="space-y-3">
      <ErrorState message="Something went wrong while showing this page." onRetry={reset} />
      <p className="text-center">
        <Link to="/" className="text-primary underline">
          Go to the overview
        </Link>
      </p>
    </div>
  )
}

/** Shown for addresses that do not exist. */
export function NotFound() {
  return (
    <div className="space-y-2 py-8 text-center">
      <p className="text-lg font-medium">We could not find that page</p>
      <Link to="/" className="text-primary underline">
        Go to the overview
      </Link>
    </div>
  )
}
