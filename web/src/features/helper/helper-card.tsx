import { Icon, type IconName } from '@/components/kit/icon'
import { cn } from '@/lib/utils'

import { useHealth } from './use-health'
import { useHelperStatus } from './use-helper-status'

interface HelperView {
  icon: IconName
  text: string
  tone: 'good' | 'warn' | 'neutral'
  more?: string
}

/** What to say about the background helper, or `null` while nothing is known yet. */
export function helperView(
  status: 'running' | 'stopped' | undefined,
  mode: 'service' | 'inProcess' | undefined,
): HelperView | null {
  if (status === 'stopped') {
    return {
      icon: 'warn',
      tone: 'warn',
      text: "SpiderRed's background helper is not running.",
      more: 'What you see may be old. Windows usually starts the helper again within a minute, and this page updates by itself when it is back. If you stopped it yourself, start the service called SpiderRed, or restart this PC.',
    }
  }
  if (mode === 'inProcess') {
    return {
      icon: 'helper',
      tone: 'neutral',
      text: 'No background helper. SpiderRed watches only while this window is open.',
      more: 'Blocking needs the helper, so it is off.',
    }
  }
  if (status === 'running' || mode === 'service') {
    return {
      icon: 'shieldOk',
      tone: 'good',
      text: 'Background helper is running. Everything stays on this PC.',
    }
  }
  return null
}

/** The note at the bottom of the side menu about the background helper. Icon only in the narrow menu. */
export function HelperCard({ slim }: { slim: boolean }) {
  const status = useHelperStatus()
  const health = useHealth()
  const view = helperView(status.data, health.data?.mode)
  if (view === null) return null
  const tone = { good: 'text-good', warn: 'text-warn', neutral: 'text-muted-foreground' }[view.tone]
  return (
    <div
      role="status"
      title={slim ? view.text : undefined}
      aria-label={slim ? view.text : undefined}
      className={cn(
        'mt-3 flex items-start gap-2.5 rounded-[14px] border border-border p-3.5 text-[13px] leading-snug whitespace-normal text-text2',
        slim && 'justify-center border-0 px-0',
      )}
    >
      <Icon name={view.icon} size={18} className={cn('mt-px', tone)} />
      {slim ? null : (
        <span>
          {view.text}
          {view.more ? <span className="mt-1 block text-muted-foreground">{view.more}</span> : null}
        </span>
      )}
    </div>
  )
}
