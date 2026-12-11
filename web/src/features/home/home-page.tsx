import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'

import type { Device } from '@/api/generated/Device'
import type { LinkQuality } from '@/api/generated/LinkQuality'
import { Button, linkStyles, TextLink } from '@/components/kit/button'
import { Icon, type IconName } from '@/components/kit/icon'
import { Chip, Tile } from '@/components/kit/labels'
import { PageColumn } from '@/components/kit/surfaces'
import { Card } from '@/components/kit/surfaces'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { newDevices } from '@/features/devices/new-devices'
import { useDevices } from '@/features/devices/use-devices'
import { useHelperStatus } from '@/features/helper/use-helper-status'
import { useBlockedStats } from '@/features/ad-blocker/use-ad-blocker'
import { InsightList } from '@/features/insights/insight-list'
import { useInsights } from '@/features/insights/use-insights'
import { NetworkDetails } from '@/features/network/network-details'
import { OtherNetworkNotice } from '@/features/network/other-network-notice'
import { useNetwork } from '@/features/network/use-network'
import { overallLevel } from '@/features/quality/overall-level'
import { formatMilliseconds, LEVEL_WORDS } from '@/features/quality/quality-text'
import { useQuality } from '@/features/quality/use-quality'
import { formatWeekdayTime, plural, timeAgo } from '@/lib/format'
import { useNow } from '@/lib/use-now'
import { cn } from '@/lib/utils'

import { blockingWord, homeHeadline } from './home-text'

/** Home: how things are right now, in a few words. */
export function HomePage() {
  const network = useNetwork()
  const devices = useDevices()
  const quality = useQuality()
  const blocking = useBlocking()
  const helper = useHelperStatus()
  const now = useNow()

  const level = overallLevel(quality.data)
  const fresh = newDevices(devices.data ?? [], now)
  const headline = homeHeadline({
    network: network.data,
    blocking: blocking.data,
    quality: quality.data,
    level,
    helperStopped: helper.data === 'stopped',
    newCount: fresh.length,
  })

  return (
    <PageColumn>
      <section className="flex flex-col gap-2.5">
        <p className="text-sm font-medium text-muted-foreground">{formatWeekdayTime(now)}</p>
        <h1 className="text-[38px] leading-[1.15] font-semibold tracking-tight">
          {headline.title}
        </h1>
        {headline.sub ? (
          <p className="max-w-[660px] text-lg [text-wrap:pretty] text-text2">{headline.sub}</p>
        ) : null}
      </section>

      <OtherNetworkNotice />

      {fresh[0] ? <NewDeviceCard device={fresh[0]} now={now} more={fresh.length - 1} /> : null}

      <section
        aria-label="Right now"
        className="grid grid-cols-[repeat(auto-fit,minmax(min(250px,100%),1fr))] gap-[18px]"
      >
        <AtHomeCard />
        <ConnectionCard />
        <BlockingCard />
      </section>

      <WorthALook />

      {network.data ? <NetworkDetails network={network.data} /> : null}
    </PageColumn>
  )
}

function NewDeviceCard({ device, now, more }: { device: Device; now: Date; more: number }) {
  return (
    <Card
      aria-label="New device"
      className="flex flex-wrap items-center gap-[22px] px-[26px] py-[22px]"
    >
      <Tile icon="unknown" size={56} tone="warn" />
      <div className="flex min-w-[240px] flex-1 flex-col gap-1.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <Chip tone="new">New</Chip>
          <h2 className="text-lg font-semibold">
            {device.name} joined {timeAgo(device.firstSeen, now)}
          </h2>
        </div>
        <p className="text-muted-foreground">
          {device.kind === 'unknown'
            ? "We can't tell what it is yet. "
            : `It looks like a ${device.kind === 'tv' ? 'TV' : 'device'}, but that is a guess. `}
          If it is yours, give it a name so it is easy to spot next time.
          {more > 0 ? ` ${plural(more, 'other device')} joined too.` : ''}
        </p>
      </div>
      <div className="flex flex-wrap gap-2.5">
        <Button variant="primary" asChild>
          <Link to="/devices/$id" params={{ id: String(device.id) }} search={{ rename: true }}>
            Give it a name
          </Link>
        </Button>
        <Button asChild>
          <Link to="/devices" search={{ sel: device.id }}>
            Show on the map
          </Link>
        </Button>
      </div>
    </Card>
  )
}

function SummaryCard({
  icon,
  title,
  children,
  link,
}: {
  icon: IconName
  title: string
  children: ReactNode
  link: ReactNode
}) {
  return (
    <article className="flex flex-col gap-[18px] rounded-[20px] border border-border bg-surface p-[26px]">
      <div className="flex items-center gap-2.5 text-muted-foreground">
        <Icon name={icon} />
        <h2 className="text-[15px] font-semibold">{title}</h2>
      </div>
      {children}
      <div className="mt-auto">{link}</div>
    </article>
  )
}

function AtHomeCard() {
  const network = useNetwork()
  const devices = useDevices()
  const now = useNow()
  const away = (devices.data ?? [])
    .filter((device) => !device.online && !device.isRouter && !device.isThisPc)
    .sort((a, b) => Date.parse(b.lastSeen) - Date.parse(a.lastSeen))[0]

  return (
    <SummaryCard
      icon="devices"
      title="At home now"
      link={
        <TextLink to="/devices" arrow>
          Open the device map
        </TextLink>
      }
    >
      {network.isPending ? <LoadingRows count={1} /> : null}
      {network.isError ? <ErrorState message={network.error.message} /> : null}
      {network.isSuccess ? (
        <>
          <div className="flex items-baseline gap-2.5">
            <span className="text-[40px] leading-none font-semibold tracking-tight tabular-nums">
              {network.data.onlineDeviceCount}
            </span>
            <span className="text-text2">
              {network.data.onlineDeviceCount === 1 ? 'device' : 'devices'} online
            </span>
          </div>
          <p className="text-sm text-muted-foreground">
            Out of {network.data.deviceCount} that SpiderRed knows.
            {away ? ` ${away.name} was last seen ${timeAgo(away.lastSeen, now)}.` : ''}
          </p>
        </>
      ) : null}
    </SummaryCard>
  )
}

function linkLine(link: LinkQuality | null | undefined): string {
  if (!link) return 'Not measured'
  if (link.silent) return 'Does not answer pings'
  if (link.level === null) return 'Checking…'
  const average = link.averageMs === null ? '' : ` · ${formatMilliseconds(link.averageMs)}`
  return `${LEVEL_WORDS[link.level]}${average}`
}

function ConnectionCard() {
  const quality = useQuality()
  const level = overallLevel(quality.data)
  const link = (
    <TextLink to="/speed" arrow>
      See speed and quality
    </TextLink>
  )
  return (
    <SummaryCard icon="feed" title="Connection" link={link}>
      {quality.isPending ? <LoadingRows count={1} /> : null}
      {quality.isError ? <ErrorState message={quality.error.message} /> : null}
      {quality.isSuccess ? (
        <>
          <div className="flex items-center gap-2.5">
            <Icon
              name={level.tone === 'warn' ? 'warn' : level.tone === 'good' ? 'okCircle' : 'info'}
              size={36}
              strokeWidth={2}
              className={cn(
                level.tone === 'good' && 'text-good',
                level.tone === 'warn' && 'text-warn',
                level.tone === 'neutral' && 'text-muted-foreground',
              )}
            />
            <span className="text-[34px] leading-tight font-semibold tracking-tight">
              {level.word}
            </span>
          </div>
          {quality.data.enabled ? (
            <div className="flex flex-col gap-1.5 text-sm">
              <div className="flex justify-between gap-3">
                <span className="text-text2">In your home</span>
                <span className="font-semibold tabular-nums">{linkLine(quality.data.home)}</span>
              </div>
              <div className="flex justify-between gap-3">
                <span className="text-text2">To the internet</span>
                <span className="font-semibold tabular-nums">
                  {linkLine(quality.data.internet)}
                </span>
              </div>
            </div>
          ) : (
            <p className="text-sm text-muted-foreground">
              The connection check is off. You can switch it on in{' '}
              <Link to="/settings" className={linkStyles}>
                Settings
              </Link>
              .
            </p>
          )}
        </>
      ) : null}
    </SummaryCard>
  )
}

function BlockingCard() {
  const blocking = useBlocking()
  const rules = useRules()
  const stats = useBlockedStats('day', true)
  const on = (rules.data ?? []).filter((rule) => rule.enabled).length
  const total = rules.data?.length ?? 0
  const blockedToday = stats.data?.blockedLookups ?? 0

  return (
    <SummaryCard
      icon="shield"
      title="Blocking"
      link={
        <TextLink to="/blocking" arrow>
          Open blocking
        </TextLink>
      }
    >
      {blocking.isPending ? <LoadingRows count={1} /> : null}
      {blocking.isError ? <ErrorState message={blocking.error.message} /> : null}
      {blocking.isSuccess ? (
        <>
          <span className="text-[34px] leading-tight font-semibold tracking-tight">
            {blockingWord(blocking.data)}
          </span>
          <p className="text-sm text-muted-foreground">
            {blockedToday > 0
              ? `${blockedToday.toLocaleString()} lookups for ads and trackers were stopped in the last day. `
              : ''}
            {rules.isSuccess
              ? `${String(on)} of ${plural(total, 'rule')} ${total === 1 ? 'is' : 'are'} switched on.`
              : ''}
          </p>
        </>
      ) : null}
    </SummaryCard>
  )
}

function WorthALook() {
  const insights = useInsights()
  return (
    <section aria-label="Worth a look this week" className="flex flex-col gap-3.5">
      <div className="flex flex-wrap items-baseline justify-between gap-3">
        <h2 className="text-[21px] font-semibold tracking-tight">Worth a look this week</h2>
        <TextLink to="/past">Read your weekly summary</TextLink>
      </div>
      {insights.isPending ? <LoadingRows count={2} /> : null}
      {insights.isError ? (
        <ErrorState message={insights.error.message} onRetry={() => void insights.refetch()} />
      ) : null}
      {insights.isSuccess ? <InsightList items={insights.data.items} /> : null}
    </section>
  )
}
