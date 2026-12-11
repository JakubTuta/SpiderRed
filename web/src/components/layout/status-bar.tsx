import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'

import { AlertsButton } from '@/features/alerts/alerts-popover'
import { newDevices } from '@/features/devices/new-devices'
import { useDevices } from '@/features/devices/use-devices'
import { useBlocking } from '@/features/blocking/use-blocking'
import { useLiveSpeed } from '@/features/live/use-live-speed'
import { useNetwork } from '@/features/network/use-network'
import { overallLevel } from '@/features/quality/overall-level'
import { useQuality } from '@/features/quality/use-quality'
import { useRateUnit } from '@/lib/use-rate-unit'
import { useNow } from '@/lib/use-now'
import { useTheme } from '@/lib/use-theme'
import { cn } from '@/lib/utils'

import { Chip } from '@/components/kit/labels'
import { Button } from '@/components/kit/button'
import { Icon } from '@/components/kit/icon'

const ITEM =
  'inline-flex h-[30px] items-center gap-[7px] rounded-lg px-2.5 text-[13px] whitespace-nowrap text-text2 hover:bg-hover hover:text-foreground'

function Separator() {
  return <span aria-hidden="true" className="h-[18px] w-px shrink-0 bg-border" />
}

function BarLink({ to, title, children }: { to: string; title?: string; children: ReactNode }) {
  return (
    <Link to={to} title={title} className={ITEM}>
      {children}
    </Link>
  )
}

const BLOCKING_WORD = {
  on: 'On',
  paused: 'Paused',
  notWorking: 'Not working',
  needsService: 'Needs the helper',
} as const

/** The bar at the bottom of every page: speed, devices, connection, blocking, theme and alerts. */
export function StatusBar({ live }: { live: boolean }) {
  const speed = useLiveSpeed()
  const network = useNetwork()
  const devices = useDevices()
  const quality = useQuality()
  const blocking = useBlocking()
  const now = useNow()
  const { dark, choose } = useTheme()
  const { rate } = useRateUnit()

  const last = speed.data?.points.at(-1)?.thisPc
  const fresh = newDevices(devices.data ?? [], now).length
  const level = overallLevel(quality.data)
  const online = network.data?.onlineDeviceCount

  return (
    <footer
      aria-label="Status"
      className="relative z-5 flex h-[38px] flex-none items-center gap-0.5 overflow-x-auto border-t border-border bg-bar px-2 text-[13px]"
    >
      <BarLink
        to="/speed"
        title="What this PC downloads and uploads right now. This is not your top speed: run the speed test on Speed and quality for that."
      >
        <span className="text-muted-foreground">Now</span>
        <Icon name="down" size={16} className="text-chart" />
        <b className="font-semibold text-foreground tabular-nums">
          {last ? rate(last.downloadBytesPerSec) : '–'}
        </b>
        <Icon name="up" size={16} className="text-chart2" />
        <b className="font-semibold text-foreground tabular-nums">
          {last ? rate(last.uploadBytesPerSec) : '–'}
        </b>
      </BarLink>
      <Separator />
      <BarLink to="/devices">
        <Icon name="devices" size={16} />
        <b className="font-semibold text-foreground">{online ?? '–'}</b> online
        {fresh > 0 ? (
          <Chip tone="new" className="px-[7px] py-0 text-[11px]">
            {fresh} new
          </Chip>
        ) : null}
      </BarLink>
      <Separator />
      <BarLink to="/speed">
        {level.tone === 'warn' ? (
          <Icon name="warn" size={16} className="text-warn" />
        ) : (
          <span
            aria-hidden="true"
            className={cn(
              'box-border size-[9px] rounded-full',
              level.tone === 'good' ? 'bg-good' : 'border-[1.5px] border-muted-foreground',
            )}
          />
        )}
        Connection <b className="font-semibold text-foreground">{level.word}</b>
      </BarLink>
      <Separator />
      <BarLink to="/blocking">
        <Icon name="shield" size={16} />
        Blocking{' '}
        <b className="font-semibold text-foreground">
          {blocking.data ? BLOCKING_WORD[blocking.data.state] : '–'}
        </b>
      </BarLink>
      {live ? null : (
        <>
          <Separator />
          <span role="status" className="inline-flex items-center gap-1.5 px-2.5 text-warn">
            <Icon name="warn" size={16} />
            Reconnecting…
          </span>
        </>
      )}
      <span className="flex-1" />
      <Button
        variant="ghost"
        size="sm"
        className="h-[30px] gap-1.5 px-2.5 text-[13px] text-text2"
        icon={dark ? 'sun' : 'moon'}
        aria-label={dark ? 'Switch to the light theme' : 'Switch to the dark theme'}
        onClick={() => {
          choose(dark ? 'light' : 'dark')
        }}
      >
        {dark ? 'Light' : 'Dark'}
      </Button>
      <AlertsButton />
    </footer>
  )
}
