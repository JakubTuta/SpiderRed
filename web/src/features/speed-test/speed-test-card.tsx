import { canTestSpeed } from '@/api/speed-test'
import type { SpeedTestResult } from '@/api/generated/SpeedTestResult'
import type { SpeedTestStatus } from '@/api/generated/SpeedTestStatus'
import { Button } from '@/components/kit/button'
import { HelpTip } from '@/components/kit/help-tip'
import { Icon } from '@/components/kit/icon'
import { Notice, Unavailable } from '@/components/kit/messages'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { formatMilliseconds } from '@/features/quality/quality-text'
import { formatDateTime, timeAgo } from '@/lib/format'
import { useRateUnit } from '@/lib/use-rate-unit'

import { STEPS, formatMegabits, stepSentence, stepState } from './speed-test-text'
import { useSpeedTestStatus, useSpeedTests, useStartSpeedTest } from './use-speed-test'

/** Tests how fast the internet is, when the person presses the button (ADR-042). */
export function SpeedTestCard() {
  return <Section aria-label="Speed test">{canTestSpeed() ? <InApp /> : <InBrowser />}</Section>
}

function Header({ children }: { children?: React.ReactNode }) {
  return (
    <SectionHeader
      title={
        <span className="flex items-center gap-1.5">
          Speed test
          <HelpTip label="What does the speed test send?">
            Only when you press the button, SpiderRed downloads and uploads some test data from a
            Cloudflare server. That is up to about 200 MB, so it uses some of your data allowance.
            Cloudflare sees your internet address and the time, like any website you open. SpiderRed
            sends nothing about your PC, your network or your devices.
          </HelpTip>
        </span>
      }
      hint="Measures the most your internet can do. Takes about 20 seconds and uses up to 200 MB of your data. It talks to a Cloudflare server."
    >
      {children}
    </SectionHeader>
  )
}

/** In a browser there is no app to run the test, but past results can be shown. */
function InBrowser() {
  const tests = useSpeedTests()
  const last = tests.data?.items[0] ?? null
  return (
    <>
      <Header />
      <Unavailable title="Not available in a browser">
        The speed test runs in the SpiderRed app on your PC. Open SpiderRed there to try it.
      </Unavailable>
      {tests.isError ? (
        <ErrorState message={tests.error.message} onRetry={() => void tests.refetch()} />
      ) : null}
      {last ? <Result result={last} /> : null}
      <Earlier items={tests.data?.items ?? []} shown={last} />
    </>
  )
}

function InApp() {
  const status = useSpeedTestStatus()
  const tests = useSpeedTests()
  const start = useStartSpeedTest()

  if (status.isPending) {
    return (
      <>
        <Header />
        <LoadingRows count={1} />
      </>
    )
  }
  if (status.isError) {
    return (
      <>
        <Header />
        <ErrorState message={status.error.message} onRetry={() => void status.refetch()} />
      </>
    )
  }
  const state: SpeedTestStatus = status.data
  const running = state.state === 'running'
  const last = state.state === 'done' ? state.result : (tests.data?.items[0] ?? null)

  return (
    <>
      <Header>
        <Button
          variant="primary"
          icon="speed"
          disabled={start.isPending || running}
          onClick={() => {
            start.mutate()
          }}
        >
          {running
            ? 'Testing…'
            : state.state === 'failed'
              ? 'Try again'
              : last
                ? 'Test again'
                : 'Test my speed'}
        </Button>
      </Header>
      {state.state === 'failed' ? (
        <Notice tone="warn" role="alert" title="The speed test did not work">
          {state.message}
        </Notice>
      ) : null}
      {start.isError ? (
        <Notice tone="warn" role="alert" title="We could not start the test">
          {start.error.message}
        </Notice>
      ) : null}
      {state.state === 'running' ? (
        <Running state={state} />
      ) : last ? (
        <Result result={last} />
      ) : (
        <p className="text-sm text-muted-foreground">
          You have not tested your speed yet. It takes about 20 seconds.
        </p>
      )}
      <Earlier items={tests.data?.items ?? []} shown={last} />
    </>
  )
}

function Running({ state }: { state: Extract<SpeedTestStatus, { state: 'running' }> }) {
  const { unit } = useRateUnit()
  const done = STEPS.filter(({ step }) => stepState(step, state.step) === 'done').length
  return (
    <div className="flex flex-col gap-3.5">
      <p role="status" className="font-semibold">
        {stepSentence(state.step)}
      </p>
      <ol className="grid grid-cols-3 gap-3">
        {STEPS.map(({ step, name }) => {
          const progress = stepState(step, state.step)
          return (
            <li key={step} className="rounded-2xl border border-border px-4 py-3">
              <p className="flex items-center gap-1.5 text-[13px] text-muted-foreground">
                {progress === 'done' ? <Icon name="check" size={14} /> : null}
                {name}
              </p>
              <p className="mt-1 text-xl font-semibold tabular-nums">
                {progress === 'now' && state.mbps !== null && step !== 'latency'
                  ? formatMegabits(state.mbps, unit)
                  : progress === 'done'
                    ? 'Done'
                    : progress === 'now'
                      ? 'Now…'
                      : 'Waiting'}
              </p>
            </li>
          )
        })}
      </ol>
      <div
        role="progressbar"
        aria-label="Speed test progress"
        aria-valuemin={0}
        aria-valuemax={STEPS.length}
        aria-valuenow={done}
        className="h-2 overflow-hidden rounded-full bg-track"
      >
        <div
          className="h-full rounded-full bg-brand-text transition-[width]"
          style={{ width: `${String(((done + 0.5) / STEPS.length) * 100)}%` }}
        />
      </div>
    </div>
  )
}

/** What one test found, in words and in numbers. */
function Result({ result }: { result: SpeedTestResult }) {
  const { unit } = useRateUnit()
  return (
    <div className="flex flex-col gap-3.5">
      <p className="font-semibold">{result.summary}</p>
      <dl className="grid grid-cols-3 gap-3">
        <Figure label="Delay" value={formatMilliseconds(result.latencyMs)} />
        <Figure label="Download" value={formatMegabits(result.downloadMbps, unit)} />
        <Figure label="Upload" value={formatMegabits(result.uploadMbps, unit)} />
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
    <div className="rounded-2xl border border-border px-4 py-3">
      <dt className="text-[13px] text-muted-foreground">{label}</dt>
      <dd className="m-0 mt-1 text-xl font-semibold tabular-nums">{value}</dd>
    </div>
  )
}

/** The tests that were run before, except the one that is shown above. */
function Earlier({
  items,
  shown,
}: {
  items: readonly SpeedTestResult[]
  shown: SpeedTestResult | null
}) {
  const { unit } = useRateUnit()
  const earlier = items.filter((test) => test.at !== shown?.at)
  if (earlier.length === 0) return null
  return (
    <div>
      <h3 className="mb-1 text-sm font-semibold text-text2">Earlier results</h3>
      <ul className="divide-y divide-line text-sm">
        {earlier.map((test) => (
          <li
            key={test.at}
            className="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-1 py-3"
          >
            <span className="font-medium">{formatDateTime(test.at)}</span>
            <span className="flex gap-6 text-text2 tabular-nums">
              <span>
                <span className="sr-only">Download </span>↓{' '}
                {formatMegabits(test.downloadMbps, unit)}
              </span>
              <span>
                <span className="sr-only">Upload </span>↑ {formatMegabits(test.uploadMbps, unit)}
              </span>
              <span>
                <span className="sr-only">Delay </span>
                {formatMilliseconds(test.latencyMs)}
              </span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  )
}
