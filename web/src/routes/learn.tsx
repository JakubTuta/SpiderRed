import { createFileRoute, useLocation } from '@tanstack/react-router'

import { LearnPage } from '@/features/help/learn-page'

export const Route = createFileRoute('/learn')({
  component: Learn,
})

function Learn() {
  const { hash } = useLocation()
  return <LearnPage focus={hash} />
}
