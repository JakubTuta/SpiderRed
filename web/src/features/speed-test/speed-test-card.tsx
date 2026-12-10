import { CircleCheck, Circle, LoaderCircle } from 'lucide-react'
import { useId } from 'react'

import { canTestSpeed } from '@/api/speed-test'
import type { SpeedTestResult } from '@/api/generated/SpeedTestResult'
import type { SpeedTestStatus } from '@/api/generated/SpeedTestStatus'
import { HelpTip } from '@/components/layout/help-tip'
import { ErrorState, LoadingRows, Query } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { formatMilliseconds } from '@/features/quality/quality-text'
import { timeAgo } from '@/lib/format'

import { STEPS, formatMegabits, stepSentence, stepState } from './speed-test-text'
import { useSpeedTestStatus, useSpeedTests, useStartSpeedTest } from './use-speed-test'

/** Tests how fast the internet is, when the person presses the button (ADR-042). */
export function SpeedTestCard() {
  const titleId = useId()
  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>Internet speed</span>
          <HelpTip label="What does the speed test send?">
            Only when you press the button, SpiderRed downloads and uploads some test data from a
            Cloudflare server. That is up to about 200 MB, so it uses some of your data allowance.
            Cloudflare sees your internet address and the time, like any website you open. SpiderRed
            sends nothing about your PC, your network or your devices.
          </HelpTip>
        </CardTitle>
      </CardHeader>
      <CardContent>{canTestSpeed() ? <InApp /> : <InBrowser />}</CardContent>
    </Card>
  )
}

/** In a browser there is no app to run the test, but past results can be shown. */
function InBrowser() {
  const tests = useSpeedTests()
  return (
    <div className="space-y-3">
      <p className="text-sm text-muted-foreground">
        The speed test runs in the SpiderRed app on your PC. Open SpiderRed there to try it.
      </p>
      <Query result={tests}>
        {(list) => (list.items[0] ? <Result result={list.items[0]} /> : null)}
      </Query>
    </div>
  )
}

function InApp() {
  const status = useSpeedTestStatus()
  const tests = useSpeedTests()
  const start = useStartSpeedTest()

  if (status.isPending) return <LoadingRows count={1} />
  if (status.isError) {
    return <ErrorState message={status.error.message} onRetry={() => void status.refetch()} />
  }
  const state: SpeedTestStatus = status.data

  if (state.state === 'running') return <Running state={state} />

  const press = () => {
    start.mutate()
  }
  const last = state.state === 'done' ? state.result : (tests.data?.items[0] ?? null)

  return (
    <div className="space-y-3">
      {state.state === 'failed' ? (
        <Alert variant="destructive">
          <AlertTitle>The speed test did not work</AlertTitle>
          <AlertDescription>{state.message}</AlertDescription>
        </Alert>
      ) : null}
      {start.isError ? (
        <Alert variant="destructive">
          <AlertTitle>We could not start the test</AlertTitle>
          <AlertDescription>{start.error.message}</AlertDescription>
        </Alert>
      ) : null}
      {last ? (
        <Result result={last} />
      ) : (
        <p className="text-sm text-muted-foreground">
          You have not tested your speed yet. It takes about 20 seconds.
        </p>
      )}
      <Button onClick={press} disabled={start.isPending}>
        {state.state === 'failed' ? 'Try again' : last ? 'Test again' : 'Test my speed'}
      </Button>
    </div>
  )
}

function Running({ state }: { state: Extract<SpeedTestStatus, { state: 'running' }> }) {
  return (
    <div className="space-y-3">
      <p role="status" className="font-medium">
        {stepSentence(state.step)}
      </p>
      {state.mbps === null ? null : (
        <p className="text-3xl font-semibold tabular-nums" aria-hidden="true">
          {formatMegabits(state.mbps)}
        </p>
      )}
      <ol className="flex flex-wrap gap-x-6 gap-y-1 text-sm">
        {STEPS.map(({ step, name }) => {
          const progress = stepState(step, state.step)
          const Icon =
            progress === 'done' ? CircleCheck : progress === 'now' ? LoaderCircle : Circle
          return (
            <li key={step} className="flex items-center gap-1.5">
              <Icon
                className={progress === 'now' ? 'size-4 animate-spin' : 'size-4'}
                aria-hidden="true"
              />
              <span className={progress === 'now' ? 'font-medium' : 'text-muted-foreground'}>
                {name}
              </span>
              <span className="text-muted-foreground">
                {progress === 'done' ? '(done)' : progress === 'now' ? '(now)' : '(waiting)'}
              </span>
            </li>
          )
        })}
      </ol>
    </div>
  )
}

/** What one test found, in words and in numbers. */
function Result({ result }: { result: SpeedTestResult }) {
  return (
    <div className="space-y-2">
      <p className="font-medium">{result.summary}</p>
      <dl className="grid grid-cols-3 gap-3 text-sm">
        <Figure label="Download" value={formatMegabits(result.downloadMbps)} />
        <Figure label="Upload" value={formatMegabits(result.uploadMbps)} />
        <Figure label="Delay" value={formatMilliseconds(result.latencyMs)} />
      </dl>
      <p className="text-sm text-muted-foreground">
        Tested {timeAgo(result.at)} with a Cloudflare test server
        {result.server === null ? '' : ` (${result.server})`}.
      </p>
    </div>
  )
}

function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="text-lg font-semibold tabular-nums">{value}</dd>
    </div>
  )
}
