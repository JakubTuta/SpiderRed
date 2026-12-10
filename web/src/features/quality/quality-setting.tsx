import type { Settings } from '@/api/generated/Settings'
import { HelpTip } from '@/components/layout/help-tip'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useUpdateSettings } from '@/features/settings/use-settings'

/** The switch for the connection check. On until the person turns it off. */
export function QualitySetting({ settings }: { settings: Settings }) {
  const update = useUpdateSettings()
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending
    ? (update.variables.qualityCheck ?? settings.qualityCheck)
    : settings.qualityCheck

  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle>
            <Label htmlFor="quality-check" className="text-base">
              Check my connection
            </Label>
          </CardTitle>
          <Switch
            id="quality-check"
            checked={enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              update.mutate({ qualityCheck: checked })
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Every few seconds SpiderRed sends a tiny &quot;are you there?&quot; message to your router
          and to the name server your PC uses, to see how fast and reliable your connection is.{' '}
          <HelpTip label="What does this send?">
            It is a ping: 32 empty bytes. It says nothing about you. The name server is the address
            your PC asks for website names. Switch this off and SpiderRed sends nothing.
          </HelpTip>
        </p>
      </CardHeader>
      {update.isError ? (
        <CardContent>
          <Alert variant="destructive">
            <AlertTitle>We could not save this</AlertTitle>
            <AlertDescription>{update.error.message}</AlertDescription>
          </Alert>
        </CardContent>
      ) : null}
    </Card>
  )
}
