import { Link } from '@tanstack/react-router'

import logo from '@/assets/icon-rounded.png'
import { Chip } from '@/components/kit/labels'
import { Icon, type IconName } from '@/components/kit/icon'
import { useBlocking } from '@/features/blocking/use-blocking'
import { newDevices } from '@/features/devices/new-devices'
import { useDevices } from '@/features/devices/use-devices'
import { HelperCard } from '@/features/helper/helper-card'
import { useNow } from '@/lib/use-now'
import { cn } from '@/lib/utils'

interface NavItem {
  to:
    | '/'
    | '/devices'
    | '/programs'
    | '/speed'
    | '/live'
    | '/past'
    | '/blocking'
    | '/learn'
    | '/settings'
  label: string
  icon: IconName
}

const MAIN: readonly NavItem[] = [
  { to: '/', label: 'Home', icon: 'home' },
  { to: '/devices', label: 'Devices', icon: 'devices' },
  { to: '/programs', label: 'Programs', icon: 'programs' },
  { to: '/speed', label: 'Speed and quality', icon: 'speed' },
  { to: '/live', label: 'Live feed', icon: 'feed' },
  { to: '/past', label: 'The past', icon: 'past' },
  { to: '/blocking', label: 'Blocking', icon: 'shield' },
]

const BOTTOM: readonly NavItem[] = [
  { to: '/learn', label: 'Learn', icon: 'learn' },
  { to: '/settings', label: 'Settings', icon: 'settings' },
]

const NAV =
  'relative flex h-11 w-full flex-none items-center gap-3 rounded-xl px-3.5 text-[15px] font-medium whitespace-nowrap text-foreground hover:bg-hover'

function NavLink({
  item,
  slim,
  badge,
  badgeTone,
  spoken,
}: {
  item: NavItem
  slim: boolean
  badge?: string
  badgeTone?: 'new' | 'warn'
  /** The full name for screen readers, with the badge in words. */
  spoken?: string
}) {
  return (
    <Link
      to={item.to}
      title={item.label}
      aria-label={spoken ?? (slim ? item.label : undefined)}
      activeOptions={{ exact: item.to === '/' }}
      className={cn(NAV, slim && 'justify-center px-0')}
      activeProps={{
        'aria-current': 'page',
        className: 'bg-brand-tint font-semibold [&_svg]:text-brand-text',
      }}
    >
      <Icon name={item.icon} />
      {slim ? null : <span>{item.label}</span>}
      {badge ? (
        slim ? (
          <span
            aria-hidden="true"
            className={cn(
              'absolute top-[7px] right-[9px] size-2.5 rounded-full',
              badgeTone === 'new' ? 'bg-new' : 'bg-warn',
            )}
          />
        ) : (
          <Chip tone={badgeTone} className="ml-auto">
            {badge}
          </Chip>
        )
      ) : null}
    </Link>
  )
}

/** The main menu. 248 px wide, or 72 px with icons only. */
export function Sidebar({ slim, onToggle }: { slim: boolean; onToggle: () => void }) {
  const devices = useDevices()
  const blocking = useBlocking()
  const now = useNow()
  const fresh = newDevices(devices.data ?? [], now).length
  const paused = blocking.data?.state === 'paused'

  return (
    <nav
      aria-label="Main"
      className={cn(
        'box-border flex flex-none flex-col gap-1 overflow-x-hidden overflow-y-auto border-r border-border px-3 pt-3 pb-4 transition-[width] duration-200',
        slim ? 'w-[72px]' : 'w-[248px]',
      )}
    >
      <div
        className={cn('flex items-center gap-2.5 px-2 pt-1 pb-3', slim && 'justify-center px-0')}
      >
        <img src={logo} alt="" className="size-7 shrink-0" />
        {slim ? null : <span className="text-lg font-semibold tracking-tight">SpiderRed</span>}
      </div>
      {MAIN.map((item) => {
        if (item.to === '/devices' && fresh > 0) {
          return (
            <NavLink
              key={item.to}
              item={item}
              slim={slim}
              badge={`${String(fresh)} new`}
              badgeTone="new"
              spoken={`Devices, ${String(fresh)} new`}
            />
          )
        }
        if (item.to === '/blocking' && paused) {
          return (
            <NavLink
              key={item.to}
              item={item}
              slim={slim}
              badge="Paused"
              badgeTone="warn"
              spoken="Blocking, paused"
            />
          )
        }
        return <NavLink key={item.to} item={item} slim={slim} />
      })}
      <div className="flex-1" />
      {BOTTOM.map((item) => (
        <NavLink key={item.to} item={item} slim={slim} />
      ))}
      <button
        type="button"
        onClick={onToggle}
        aria-label={slim ? 'Expand the menu' : 'Collapse the menu'}
        title={slim ? 'Expand the menu' : 'Collapse the menu'}
        className={cn(NAV, 'mt-1 text-[13px] text-muted-foreground', slim && 'justify-center px-0')}
      >
        <Icon name="panel" />
        {slim ? null : <span>Collapse menu</span>}
      </button>
      <HelperCard slim={slim} />
    </nav>
  )
}
