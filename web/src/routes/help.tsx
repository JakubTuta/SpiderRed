import { createFileRoute, useLocation } from '@tanstack/react-router'

import { HelpPage } from '@/features/help/help-page'

export const Route = createFileRoute('/help')({
  component: Help,
})

function Help() {
  const { hash } = useLocation()
  return <HelpPage focus={hash} />
}
