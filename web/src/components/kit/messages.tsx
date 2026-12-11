import type { ReactNode } from 'react'

import { cn } from '@/lib/utils'

import { Icon, type IconName } from './icon'

const TONES = {
  info: { box: 'bg-brand-tint', icon: 'text-brand-text', name: 'info' },
  neutral: { box: 'bg-surface2', icon: 'text-muted-foreground', name: 'info' },
  // Amber, never red. The icon and the words carry the meaning too.
  warn: { box: 'bg-warn-bg', icon: 'text-warn', name: 'warn' },
  good: { box: 'bg-good-bg', icon: 'text-good', name: 'okCircle' },
} as const satisfies Record<string, { box: string; icon: string; name: IconName }>

/** A calm message box with an icon. Warnings are amber and never red. */
export function Notice({
  tone = 'info',
  icon,
  title,
  children,
  role,
  className,
}: {
  tone?: keyof typeof TONES
  icon?: IconName
  title?: ReactNode
  children?: ReactNode
  role?: 'status' | 'alert'
  className?: string
}) {
  const style = TONES[tone]
  return (
    <div
      role={role}
      className={cn(
        'flex items-start gap-3 rounded-2xl px-[18px] py-3.5 text-sm',
        style.box,
        className,
      )}
    >
      <Icon name={icon ?? style.name} size={20} className={cn('mt-px', style.icon)} />
      <div className="min-w-0 leading-relaxed">
        {title ? <p className="font-semibold">{title}</p> : null}
        {children ? <div className={cn(title && 'mt-0.5', 'text-text2')}>{children}</div> : null}
      </div>
    </div>
  )
}

/** Shown where a control would be, for a person who is not a Windows administrator. */
export function AdminLock({ className }: { className?: string }) {
  return (
    <p className={cn('flex items-center gap-2 text-sm text-muted-foreground', className)}>
      <Icon name="lock" size={16} />
      Only a Windows administrator can change this.
    </p>
  )
}

/** A calm note that a part needs the helper, the router or another setting. It is not an error. */
export function Unavailable({
  title,
  children,
  className,
}: {
  title: ReactNode
  children?: ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        'flex items-start gap-3 rounded-2xl border border-dashed border-border2 px-[18px] py-4 text-sm',
        className,
      )}
    >
      <Icon name="lock" size={18} className="mt-0.5 text-muted-foreground" />
      <div className="leading-relaxed">
        <p className="font-semibold">{title}</p>
        {children ? <div className="mt-0.5 text-muted-foreground">{children}</div> : null}
      </div>
    </div>
  )
}
