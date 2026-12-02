import { Link } from '@tanstack/react-router'
import { Search } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'

import { useSettings } from './use-settings'

/** Points to the Settings page while "Search my network" is off. */
export function SearchHint() {
  const settings = useSettings()
  if (!settings.isSuccess || settings.data.discoveryEnabled) return null

  return (
    <Alert>
      <Search />
      <AlertTitle>Only seeing some of your devices?</AlertTitle>
      <AlertDescription>
        <p>
          Turn on{' '}
          <Link to="/settings" className="font-medium underline underline-offset-4">
            Search my network
          </Link>{' '}
          to look for all of them.
        </p>
      </AlertDescription>
    </Alert>
  )
}
