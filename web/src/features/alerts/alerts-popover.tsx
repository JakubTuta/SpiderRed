import { Popover } from 'radix-ui'
import { useState } from 'react'

import type { Alert } from '@/api/generated/Alert'
import { Button, linkStyles } from '@/components/kit/button'
import { Icon } from '@/components/kit/icon'
import { Tile } from '@/components/kit/labels'
import { useUpdateStatus } from '@/features/updates/use-updates'
import { timeAgo } from '@/lib/format'
import { useNow } from '@/lib/use-now'
import { cn } from '@/lib/utils'
import { Link } from '@tanstack/react-router'

import { useAlerts } from './use-alerts'

/** What the popover lists. The newest comes first. */
interface Entry {
  key: string
  title: string
  text: string
  when: string | null
  link: { to: '/settings'; label: string } | null
}

function fromAlert(alert: Alert): Entry {
  return {
    key: `a${String(alert.id)}`,
    title: alert.title,
    text: alert.body,
    when: alert.createdAt,
    link: null,
  }
}

/**
 * The alerts button for the status bar, and the list it opens: what SpiderRed told this PC
 * lately, and a newer version when there is one. The count is of what was not opened yet. It
 * lives in memory only.
 */
export function AlertsButton() {
  const alerts = useAlerts()
  const update = useUpdateStatus()
  const now = useNow()
  const [open, setOpen] = useState(false)
  const [seenId, setSeenId] = useState(0)
  const [updateSeen, setUpdateSeen] = useState(false)

  const items = alerts.data ?? []
  const available = update.data?.phase.state === 'available' ? update.data.phase.version : null
  const entries: Entry[] = [...items].reverse().map(fromAlert)
  if (available !== null) {
    entries.unshift({
      key: 'update',
      title: `SpiderRed ${available} is ready`,
      text: 'A newer version is available. It installs only when you click.',
      when: null,
      link: { to: '/settings', label: 'Open Settings' },
    })
  }
  const unread =
    items.filter((alert) => alert.id > seenId).length + (available !== null && !updateSeen ? 1 : 0)

  const change = (next: boolean) => {
    setOpen(next)
    if (next) {
      setSeenId(Math.max(seenId, ...items.map((alert) => alert.id)))
      setUpdateSeen(true)
    }
  }

  return (
    <Popover.Root open={open} onOpenChange={change}>
      <Popover.Trigger className="inline-flex h-[30px] items-center gap-[7px] rounded-lg bg-transparent px-2.5 text-[13px] whitespace-nowrap text-text2 hover:bg-hover hover:text-foreground">
        <Icon name="bell" size={16} />
        <b className="font-semibold text-foreground tabular-nums">{unread}</b>{' '}
        {unread === 1 ? 'alert' : 'alerts'}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          side="top"
          align="end"
          sideOffset={8}
          aria-label="Alerts"
          className="z-50 flex w-[360px] max-w-[calc(100vw-20px)] flex-col rounded-[18px] border border-border bg-surface p-2 shadow-pop outline-none"
        >
          <div className="flex items-center justify-between px-3 pt-2.5 pb-1.5">
            <span className="text-sm font-semibold text-muted-foreground">Alerts</span>
            <Popover.Close asChild>
              <Button variant="ghost" size="sm" iconOnly icon="x" aria-label="Close alerts" />
            </Popover.Close>
          </div>
          {entries.length === 0 ? (
            <p className="px-3 py-4 text-sm text-muted-foreground">
              Nothing new. SpiderRed will tell you here when a new device joins or something needs a
              look.
            </p>
          ) : (
            <ul className="max-h-[60vh] overflow-y-auto">
              {entries.map((entry) => (
                <li key={entry.key} className="flex items-start gap-3 rounded-xl p-3">
                  <Tile icon="bell" size={36} />
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="text-sm font-semibold">{entry.title}</span>
                    <span className="text-[13px] text-text2">{entry.text}</span>
                    {entry.when ? (
                      <span className="text-xs text-muted-foreground">
                        {timeAgo(entry.when, now)}
                      </span>
                    ) : null}
                    {entry.link ? (
                      <Popover.Close asChild>
                        <Link
                          to={entry.link.to}
                          className={cn(linkStyles, 'mt-1 self-start text-[13px]')}
                        >
                          {entry.link.label}
                        </Link>
                      </Popover.Close>
                    ) : null}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  )
}
