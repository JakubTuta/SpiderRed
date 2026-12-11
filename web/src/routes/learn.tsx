import { createFileRoute, useLocation } from '@tanstack/react-router'

import { HelpPage } from '@/features/help/help-page'

export const Route = createFileRoute('/learn')({
  component: Learn,
})

function Learn() {
  const { hash } = useLocation()
  return <HelpPage focus={hash} />
}
