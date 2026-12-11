import type { UpdateStatus } from '@/api/generated/UpdateStatus'
import { canUpdate } from '@/api/updates'
import { Button } from '@/components/kit/button'
import { Notice } from '@/components/kit/messages'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { timeAgo } from '@/lib/format'

import { useCheckForUpdate, useInstallUpdate, useUpdateStatus } from './use-updates'

/**
 * Looking for new versions (ADR-028): what is installed, what the app found, and the buttons to
 * look now and to install. Nothing is installed without a click. The daily check has its own
 * switch under "Watching your network".
 */
export function UpdatesSection() {
  return (
    <Section aria-label="Updates">
      <SectionHeader title="Updates" />
      {canUpdate() ? (
        <Versions />
      ) : (
        <p className="text-sm leading-relaxed text-text2">
          New versions are handled by the SpiderRed app on your PC. Open this page there to look for
          one.
        </p>
      )}
      <p className="text-sm text-muted-foreground">
        Installing only ever happens when you click. Settings, names and history stay.
      </p>
    </Section>
  )
}

/** What is installed, what was found, and the buttons. Only inside the desktop app. */
function Versions() {
  const status = useUpdateStatus()
  const check = useCheckForUpdate()
  const install = useInstallUpdate()

  if (status.isPending) return <LoadingRows count={1} />
  if (status.isError) {
    return <ErrorState message={status.error.message} onRetry={() => void status.refetch()} />
  }

  const { phase } = status.data
  const busy = check.isPending || install.isPending || phase.state === 'checking'
  const installing = install.isPending || phase.state === 'installing'

  return (
    <div className="flex flex-col gap-3.5">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-[260px] flex-1 flex-col gap-1">
          <p role="status" className="font-semibold">
            {describe(status.data, check.isPending)}
          </p>
          {phase.state === 'available' && phase.notes !== '' ? (
            <p className="max-h-32 overflow-y-auto text-sm leading-relaxed whitespace-pre-line text-text2">
              {phase.notes}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2.5">
          {phase.state === 'available' ? (
            <Button
              variant="primary"
              disabled={busy || installing}
              onClick={() => {
                install.mutate()
              }}
            >
              Install version {phase.version}
            </Button>
          ) : null}
          <Button
            disabled={busy || installing}
            onClick={() => {
              check.mutate()
            }}
          >
            Check now
          </Button>
        </div>
      </div>
      {phase.state === 'failed' ? (
        <Notice tone="warn" title="That did not work">
          {phase.message}
        </Notice>
      ) : null}
      {installing ? (
        <p className="text-sm text-muted-foreground">
          SpiderRed will close and open again by itself. Windows may ask for your permission.
        </p>
      ) : null}
      {check.isError ? (
        <Notice tone="warn" role="alert" title="We could not look for a new version">
          {check.error.message}
        </Notice>
      ) : null}
      {install.isError ? (
        <Notice tone="warn" role="alert" title="We could not start the installer">
          {install.error.message}
        </Notice>
      ) : null}
    </div>
  )
}

/** One plain sentence about where things stand. */
function describe(status: UpdateStatus, looking: boolean): string {
  const { currentVersion, phase } = status
  if (looking) return 'Looking for a new version…'
  switch (phase.state) {
    case 'notChecked':
      return `You have version ${currentVersion}. SpiderRed has not looked for a new one yet.`
    case 'checking':
      return 'Looking for a new version…'
    case 'upToDate':
      return `You have the newest version, ${currentVersion}. It looked ${timeAgo(phase.checkedAt)}.`
    case 'available':
      return `Version ${phase.version} is ready. You have version ${currentVersion}.`
    case 'installing':
      return `Installing the new version. You have version ${currentVersion}.`
    case 'failed':
      return `You have version ${currentVersion}.`
  }
}
