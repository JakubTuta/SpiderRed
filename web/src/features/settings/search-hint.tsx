import { Search } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'

import { useSettings, useUpdateSettings } from './use-settings'

/** Says that "Search my network" is off, and turns it on from here. */
export function SearchHint() {
  const settings = useSettings()
  const update = useUpdateSettings()
  if (!settings.isSuccess || settings.data.discoveryEnabled) return null

  return (
    <Alert>
      <Search />
      <AlertTitle>Only seeing some of your devices?</AlertTitle>
      <AlertDescription>
        <p>
          Search my network is off, so a device shows up only after this PC has talked to it. Turn
          it on to ask every address at home who is there. The messages stay inside your home.
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-3">
          <Button
            size="sm"
            disabled={update.isPending}
            onClick={() => {
              update.mutate({ discoveryEnabled: true })
            }}
          >
            {update.isPending ? 'Turning on…' : 'Turn on Search my network'}
          </Button>
          {update.isError ? (
            <span className="text-sm text-destructive">
              We could not turn it on: {update.error.message}
            </span>
          ) : null}
        </div>
      </AlertDescription>
    </Alert>
  )
}
