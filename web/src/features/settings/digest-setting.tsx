import type { Settings } from '@/api/generated/Settings'
import { HelpTip } from '@/components/layout/help-tip'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'

import { useUpdateSettings } from './use-settings'

/** The switch for the weekly summary notification. Off until the person turns it on. */
export function DigestSetting({ settings }: { settings: Settings }) {
  const update = useUpdateSettings()
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending
    ? (update.variables.weeklyDigest ?? settings.weeklyDigest)
    : settings.weeklyDigest

  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle>
            <Label htmlFor="weekly-digest" className="text-base">
              Send me a weekly summary
            </Label>
          </CardTitle>
          <Switch
            id="weekly-digest"
            checked={enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              update.mutate({ weeklyDigest: checked })
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Once a week, Windows shows a short note about your network. The same summary is always at
          the top of the Overview.{' '}
          <HelpTip label="When does it come?">
            It comes on Monday, or on the first day after that when SpiderRed is running. It only
            comes between 9 in the morning and 9 in the evening, while SpiderRed is running in the
            tray. When you switch it on, the first note comes next week.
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
