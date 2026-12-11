import type { LinkQuality } from '@/api/generated/LinkQuality'
import type { Quality } from '@/api/generated/Quality'
import { TextLink } from '@/components/kit/button'
import { PingBars } from '@/components/kit/charts'
import { HelpTip } from '@/components/kit/help-tip'
import { Chip, Tile } from '@/components/kit/labels'
import { Unavailable } from '@/components/kit/messages'
import { Query } from '@/components/kit/states'
import { Card } from '@/components/kit/surfaces'
import { formatDuration } from '@/lib/format'

import { formatLoss, formatMilliseconds, linkWord } from './quality-text'
import { useQuality } from './use-quality'

/** How good the way to the router and to the internet is, in words, numbers and bars. */
export function QualityCards() {
  const quality = useQuality()
  return (
    <section aria-label="Connection quality" className="flex flex-col gap-5">
      <Query result={quality}>{(data) => <Body quality={data} />}</Query>
    </section>
  )
}

function Body({ quality }: { quality: Quality }) {
  if (!quality.enabled) {
    return (
      <Unavailable title="The connection check is switched off">
        You can switch it on in <TextLink to="/settings">Settings</TextLink>.
      </Unavailable>
    )
  }
  return (
    <>
      <div className="grid gap-5 lg:grid-cols-2">
        <LinkCard
          icon="router"
          title="Inside your home"
          sub="Your router"
          link={quality.home}
          everySeconds={quality.everySeconds}
          missing="SpiderRed has no router address to check yet."
        />
        <LinkCard
          icon="globe"
          title="Out to the internet"
          sub="Name server this PC uses"
          link={quality.internet}
          everySeconds={quality.everySeconds}
          missing="This PC asks your router for names, so there is no separate way out to check."
          help
        />
      </div>
      <p className="rounded-2xl bg-surface2 px-5 py-4 leading-relaxed text-text2">
        <strong className="font-semibold text-foreground">In short:</strong> {quality.summary}
      </p>
    </>
  )
}

function LinkCard({
  icon,
  title,
  sub,
  link,
  everySeconds,
  missing,
  help,
}: {
  icon: 'router' | 'globe'
  title: string
  sub: string
  link: LinkQuality | null
  everySeconds: number
  missing: string
  help?: boolean
}) {
  return (
    <Card className="flex flex-col gap-4 p-6" aria-label={title} role="group">
      <div className="flex items-start gap-3.5">
        <Tile icon={icon} size={44} />
        <div className="min-w-0 flex-1">
          <h3 className="flex items-center gap-1.5 text-xl leading-tight font-semibold tracking-tight">
            {title}
            {help ? (
              <HelpTip label="How is this measured?">
                Every few seconds SpiderRed sends a tiny &quot;are you there?&quot; message (a ping)
                to your router, and one to the name server your PC uses to find websites. It times
                the answer, and counts the ones that never come back. You can switch this off in
                Settings.
              </HelpTip>
            ) : null}
          </h3>
          <p className="text-sm text-muted-foreground">{link ? `${sub} · ${link.address}` : sub}</p>
        </div>
        {link ? <LevelChip link={link} /> : null}
      </div>
      {link === null ? (
        <p className="text-sm text-muted-foreground">{missing}</p>
      ) : (
        <Details link={link} everySeconds={everySeconds} />
      )}
    </Card>
  )
}

function LevelChip({ link }: { link: LinkQuality }) {
  const word = linkWord(link)
  if (link.silent) return <Chip>{word}</Chip>
  if (link.level === 'good') {
    return (
      <Chip tone="good" icon="check">
        {word}
      </Chip>
    )
  }
  if (link.level === null) return <Chip>{word}</Chip>
  return (
    <Chip tone="warn" icon="warn">
      {word}
    </Chip>
  )
}

function Details({ link, everySeconds }: { link: LinkQuality; everySeconds: number }) {
  const measured = link.averageMs !== null
  const span = formatDuration(link.recentMs.length * everySeconds)
  const lost = link.recentMs.filter((ms) => ms === null).length
  return (
    <>
      {link.silent ? (
        <p className="text-sm text-muted-foreground">
          This address ignores pings. That is not the connection&apos;s fault.
        </p>
      ) : null}
      <dl className="grid grid-cols-4 gap-3">
        <Figure label="Lost" value={link.samples > 0 ? formatLoss(link.lossPercent) : '—'} />
        <Figure label="Average" value={measured ? formatMilliseconds(link.averageMs ?? 0) : '—'} />
        <Figure
          label="Slowest"
          value={link.slowestMs === null ? '—' : formatMilliseconds(link.slowestMs)}
        />
        <Figure
          label="Wobble"
          value={link.jitterMs === null ? '—' : formatMilliseconds(link.jitterMs)}
        />
      </dl>
      {link.recentMs.length > 1 ? (
        <div className="flex flex-col gap-1.5">
          <PingBars
            pings={link.recentMs.map((ms) => ({
              ms,
              label: ms === null ? 'No answer' : formatMilliseconds(ms),
            }))}
            ariaLabel={`The last ${span}: ${String(link.recentMs.length)} pings, ${String(lost)} with no answer`}
          />
          <div
            aria-hidden="true"
            className="grid grid-cols-3 text-[13px] text-muted-foreground [&>:nth-child(2)]:text-center [&>:nth-child(3)]:text-right"
          >
            <span>{span} ago</span>
            <span>Striped = no answer</span>
            <span>Now</span>
          </div>
        </div>
      ) : null}
    </>
  )
}

function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-[13px] text-muted-foreground">{label}</dt>
      <dd className="m-0 text-[22px] leading-tight font-semibold tabular-nums">{value}</dd>
    </div>
  )
}
