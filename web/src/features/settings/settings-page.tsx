import { useState } from 'react'

import type { Settings } from '@/api/generated/Settings'
import { Button } from '@/components/kit/button'
import { Segmented } from '@/components/kit/controls'
import { Chip } from '@/components/kit/labels'
import { Notice } from '@/components/kit/messages'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import {
  Card,
  PageColumn,
  PageHeader,
  Section,
  SectionHeader,
  RowList,
} from '@/components/kit/surfaces'
import { helperView } from '@/features/helper/helper-card'
import { useHealth } from '@/features/helper/use-health'
import { useHelperStatus } from '@/features/helper/use-helper-status'
import { DeleteHistorySetting, KeepHistorySetting } from '@/features/history/keep-history'
import { NameServerStateChip } from '@/features/lookups/name-server-card'
import { statusSentence } from '@/features/lookups/sensor-text'
import { SetupWizard } from '@/features/lookups/setup-wizard'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { UpdatesSection } from '@/features/updates/update-setting'
import type { RateUnit, ThemeChoice } from '@/lib/screen-flags'
import { useRateUnit } from '@/lib/use-rate-unit'
import { useTheme } from '@/lib/use-theme'

import { RouterSetting } from './router-setting'
import { SettingRow, SwitchSetting } from './setting-row'
import { useSettings, useUpdateSettings } from './use-settings'

const THEMES: { value: ThemeChoice; label: string }[] = [
  { value: 'system', label: 'Match Windows' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
]

/** Look, what SpiderRed watches, history, advanced choices, updates and privacy. */
export function SettingsPage() {
  const settings = useSettings()
  const health = useHealth()

  return (
    <PageColumn className="max-w-[900px]">
      <PageHeader
        title="Settings"
        subtitle="Each switch works on its own. Changes save straight away."
      />

      <ThemeSection />

      {settings.isPending ? <LoadingRows count={3} /> : null}
      {settings.isError ? (
        <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
      ) : null}
      {settings.isSuccess ? (
        <>
          <SpeedSection settings={settings.data} />
          <WatchSection settings={settings.data} />
          <HistorySection historyDays={settings.data.historyDays} />
          <AdvancedSection settings={settings.data} />
        </>
      ) : null}

      <UpdatesSection />
      <PrivacySection />

      <p className="text-sm text-muted-foreground">
        {health.isSuccess ? `SpiderRed ${health.data.version}. ` : ''}Use it only on a network you
        own or look after.
      </p>
    </PageColumn>
  )
}

function ThemeSection() {
  const { choice, choose } = useTheme()
  return (
    <Section aria-label="Look">
      <SectionHeader title="Look" />
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <span className="font-semibold">Theme</span>
          <span className="text-sm text-muted-foreground">
            The sun and moon button at the bottom switches it too.
          </span>
        </div>
        <Segmented label="Theme" value={choice} onChange={choose} options={THEMES} />
      </div>
    </Section>
  )
}

const UNITS: { value: RateUnit; label: string }[] = [
  { value: 'bytes', label: 'Bytes (MB/s)' },
  { value: 'bits', label: 'Bits (Mbit/s)' },
]

const INTERVALS = [1, 2, 5, 10] as const

/** How speeds are written, and how often SpiderRed reads the speed of this PC. */
function SpeedSection({ settings }: { settings: Settings }) {
  const { unit, choose } = useRateUnit()
  const update = useUpdateSettings()
  // While a change is being saved, show the new choice right away.
  const seconds = update.isPending
    ? (update.variables.liveIntervalSecs ?? settings.liveIntervalSecs)
    : settings.liveIntervalSecs
  return (
    <Section aria-label="Speed">
      <SectionHeader title="Speed" />
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex max-w-[480px] flex-col gap-0.5">
          <span className="font-semibold">Show speeds in</span>
          <span className="text-sm leading-relaxed text-muted-foreground">
            Internet providers sell speed in bits: 100 Mbit/s is about 12 MB/s. Your files and
            downloads are measured in bytes. This changes every speed in the app.
          </span>
        </div>
        <Segmented label="Show speeds in" value={unit} onChange={choose} options={UNITS} />
      </div>
      <div className="flex flex-col gap-3 border-t border-line pt-4">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex max-w-[480px] flex-col gap-0.5">
            <span className="font-semibold">Read the speed every</span>
            <span className="text-sm leading-relaxed text-muted-foreground">
              How often SpiderRed reads how fast this PC moves data, for the chart and the bar at
              the bottom. A shorter time shows quick changes. It always covers the last ten minutes.
              Changing it starts the chart again.
            </span>
          </div>
          <Segmented
            label="Read the speed every"
            value={String(seconds)}
            onChange={(value) => {
              update.mutate({ liveIntervalSecs: Number(value) })
            }}
            options={INTERVALS.map((secs) => ({
              value: String(secs),
              label: `${String(secs)} s`,
              ariaLabel: secs === 1 ? '1 second' : `${String(secs)} seconds`,
              disabled: update.isPending,
            }))}
          />
        </div>
        {update.isError ? (
          <Notice tone="warn" role="alert" title="We could not save this">
            {update.error.message}
          </Notice>
        ) : null}
      </div>
    </Section>
  )
}

function WatchSection({ settings }: { settings: Settings }) {
  return (
    <Card className="overflow-hidden">
      <section aria-label="Watching your network">
        <h2 className="px-[26px] pt-[22px] pb-2 text-[19px] font-semibold tracking-tight">
          Watching your network
        </h2>
        <RowList>
          <SwitchSetting settings={settings} field="discoveryEnabled" label="Search my network">
            SpiderRed asks every address at home who is there, so you see all your devices. The
            messages stay inside your home.
          </SwitchSetting>
          <SwitchSetting
            settings={settings}
            field="notifyNewDevices"
            label="Tell me about new devices"
          >
            Windows shows a note when a device you have not seen before joins your network, even
            when the window is closed.
            {settings.notifyNewDevices && !settings.discoveryEnabled
              ? ' Without Search my network, SpiderRed only notices devices that this PC talks to.'
              : ''}
          </SwitchSetting>
          <SwitchSetting settings={settings} field="weeklyDigest" label="Send me a weekly summary">
            Once a week, Windows shows a short note about your network. The same summary is always
            at the top of Home. It comes on Monday, between 9 in the morning and 9 in the evening,
            while SpiderRed runs in the tray.
          </SwitchSetting>
          <SwitchSetting settings={settings} field="qualityCheck" label="Check my connection">
            Every few seconds SpiderRed sends a tiny “are you there?” message to your router and to
            the name server your PC uses, to see how fast and reliable your connection is. It is a
            ping with nothing about you in it.
          </SwitchSetting>
          <SwitchSetting settings={settings} field="checkUpdates" label="Check for new versions">
            Once a day, SpiderRed asks GitHub whether a newer version exists. It never installs one
            by itself. GitHub can see your internet address and the time, as with any download, and
            nothing else.
          </SwitchSetting>
        </RowList>
      </section>
    </Card>
  )
}

function HistorySection({ historyDays }: { historyDays: number }) {
  return (
    <Section aria-label="History">
      <SectionHeader title="History" />
      <KeepHistorySetting historyDays={historyDays} />
      <DeleteHistorySetting />
    </Section>
  )
}

function AdvancedSection({ settings }: { settings: Settings }) {
  return (
    <Card className="overflow-hidden">
      <section aria-label="Advanced">
        <h2 className="px-[26px] pt-[22px] pb-2 text-[19px] font-semibold tracking-tight">
          Advanced
        </h2>
        <RowList>
          <NameServerRow enabled={settings.dnsSensor} />
          <RouterSetting />
          <HelperRow />
        </RowList>
      </section>
    </Card>
  )
}

function NameServerRow({ enabled }: { enabled: boolean }) {
  const sensor = useLookupSensor()
  const [open, setOpen] = useState(false)
  const status = sensor.data
  return (
    <SettingRow
      icon="server"
      title="Home name server"
      control={
        <div className="flex flex-wrap items-center gap-2.5">
          <NameServerStateChip status={status} enabled={enabled} />
          <Button
            size="sm"
            onClick={() => {
              setOpen(true)
            }}
          >
            Setup guide
          </Button>
          <SetupWizard open={open} onOpenChange={setOpen} />
        </div>
      }
    >
      {enabled && status !== undefined
        ? statusSentence(status)
        : 'Off. Needed for blocking on other devices. Switch it on under Blocking. Windows administrators only.'}
    </SettingRow>
  )
}

function HelperRow() {
  const status = useHelperStatus()
  const health = useHealth()
  const view = helperView(status.data, health.data?.mode)
  const tone = view?.tone === 'good' ? 'good' : view?.tone === 'warn' ? 'warn' : 'neutral'
  return (
    <SettingRow
      icon="helper"
      title="Background helper"
      control={
        view === null ? null : tone === 'good' ? (
          <Chip tone="good" icon="check">
            Running
          </Chip>
        ) : tone === 'warn' ? (
          <Chip tone="warn" icon="warn">
            Not running
          </Chip>
        ) : (
          <Chip tone="line">Not installed</Chip>
        )
      }
    >
      {view === null
        ? 'Looking…'
        : tone === 'good'
          ? 'It only answers SpiderRed on this PC and keeps watching when the window is closed.'
          : `${view.text} ${view.more ?? ''}`.trim()}
    </SettingRow>
  )
}

function PrivacySection() {
  return (
    <Section aria-label="Privacy">
      <SectionHeader title="Privacy" />
      <div className="grid gap-6 md:grid-cols-2">
        <div className="flex flex-col gap-2.5">
          <h3 className="text-base font-semibold">SpiderRed never</h3>
          <ul className="m-0 flex list-disc flex-col gap-1.5 pl-5 text-sm leading-normal text-text2">
            <li>reads messages, passwords or pages</li>
            <li>sends anything about you anywhere</li>
            <li>needs an account</li>
            <li>blocks anything by itself</li>
          </ul>
        </div>
        <div className="flex flex-col gap-2.5">
          <h3 className="text-base font-semibold">The only things that leave this PC</h3>
          <ul className="m-0 flex list-disc flex-col gap-1.5 pl-5 text-sm leading-normal text-text2">
            <li>A daily check for a new version</li>
            <li>Downloads of block lists you switched on</li>
            <li>A speed test, only when you press the button</li>
            <li>Tiny pings to your router and name server</li>
          </ul>
        </div>
      </div>
      <p className="rounded-xl bg-surface2 px-3.5 py-3 text-sm leading-relaxed">
        SpiderRed can show which devices were home and when. If other people live with you, tell
        them it is running.
      </p>
    </Section>
  )
}
