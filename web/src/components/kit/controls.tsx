import { Switch } from 'radix-ui'
import { useId, type ComponentProps, type ReactNode } from 'react'

import { cn } from '@/lib/utils'

import { Icon, type IconName } from './icon'
import { Tile } from './labels'

export interface SegmentedOption<T extends string> {
  value: T
  label: ReactNode
  disabled?: boolean
  /** Spoken name when the label is not plain text. */
  ariaLabel?: string
}

/** A row of buttons where one is chosen, like tabs for a view. */
export function Segmented<T extends string>({
  value,
  onChange,
  options,
  label,
  className,
}: {
  value: T
  onChange: (value: T) => void
  options: readonly SegmentedOption<T>[]
  /** Names the group for screen readers. */
  label: string
  className?: string
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className={cn(
        'inline-flex flex-wrap gap-0.5 rounded-xl border border-border bg-surface2 p-[3px]',
        className,
      )}
    >
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={option.value === value}
          aria-label={option.ariaLabel}
          disabled={option.disabled}
          onClick={() => {
            onChange(option.value)
          }}
          className={cn(
            'h-[34px] rounded-[9px] px-3.5 text-sm font-medium whitespace-nowrap text-text2 hover:text-foreground disabled:cursor-not-allowed disabled:opacity-50',
            option.value === value &&
              'bg-surface font-semibold text-foreground shadow-[0_0_0_1px_var(--border2)]',
          )}
        >
          {option.label}
        </button>
      ))}
    </div>
  )
}

/** An on/off switch. The accessible name comes from `label`, shown or not. */
export function OnOffSwitch({
  checked,
  onCheckedChange,
  label,
  showWord,
  disabled,
  className,
}: {
  checked: boolean
  onCheckedChange: (checked: boolean) => void
  label: string
  /** Show the word "On" or "Off" next to the switch. */
  showWord?: boolean
  disabled?: boolean
  className?: string
}) {
  return (
    <span className={cn('inline-flex items-center gap-2.5', className)}>
      <Switch.Root
        checked={checked}
        onCheckedChange={onCheckedChange}
        disabled={disabled}
        aria-label={label}
        className="relative box-border h-7 w-[46px] shrink-0 rounded-full border-[1.5px] border-muted-foreground bg-surface2 p-0 transition-colors disabled:cursor-not-allowed disabled:opacity-50 data-[state=checked]:border-sw-on data-[state=checked]:bg-sw-on"
      >
        <Switch.Thumb className="absolute top-[3px] left-[3px] size-[19px] rounded-full bg-muted-foreground transition-transform data-[state=checked]:translate-x-[18px] data-[state=checked]:bg-sw-knob" />
      </Switch.Root>
      {showWord ? (
        <span aria-hidden="true" className="w-7 text-sm font-medium text-text2">
          {checked ? 'On' : 'Off'}
        </span>
      ) : null}
    </span>
  )
}

/** A big selectable card with an icon, a title and a line of help. */
export function OptionCard({
  selected,
  onSelect,
  icon,
  title,
  children,
  disabled,
}: {
  selected: boolean
  onSelect: () => void
  icon: IconName
  title: ReactNode
  children?: ReactNode
  disabled?: boolean
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      disabled={disabled}
      onClick={onSelect}
      className={cn(
        'box-border flex w-full items-center gap-3.5 rounded-2xl border-[1.5px] border-border bg-surface px-[18px] py-4 text-left hover:bg-hover disabled:cursor-not-allowed disabled:opacity-50',
        selected && 'border-brand-text bg-brand-tint',
      )}
    >
      <Tile icon={icon} size={44} tone={selected ? 'brand' : 'neutral'} />
      <span className="min-w-0">
        <span className="block font-semibold">{title}</span>
        {children ? (
          <span className="mt-0.5 block text-sm text-muted-foreground">{children}</span>
        ) : null}
      </span>
    </button>
  )
}

/** A search box with a magnifier and a hidden label. */
export function SearchField({
  label,
  className,
  ...props
}: Omit<ComponentProps<'input'>, 'type'> & { label: string }) {
  const id = useId()
  return (
    <div className={cn('relative min-w-0', className)}>
      <label htmlFor={id} className="sr-only">
        {label}
      </label>
      <Icon
        name="search"
        size={18}
        className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted-foreground"
      />
      <input
        id={id}
        type="search"
        className="box-border h-10 w-full min-w-0 rounded-xl border border-border2 bg-surface pr-3 pl-10 text-sm text-foreground placeholder:text-muted-foreground"
        {...props}
      />
    </div>
  )
}

/** A plain text field in the same style. Pair it with a visible label. */
export function TextField({ className, ...props }: ComponentProps<'input'>) {
  return (
    <input
      className={cn(
        'box-border h-10 min-w-0 rounded-xl border border-border2 bg-surface px-3 text-sm text-foreground placeholder:text-muted-foreground disabled:opacity-50',
        className,
      )}
      {...props}
    />
  )
}

/** A native select in the same style. Pair it with a visible label. */
export function SelectField({ className, ...props }: ComponentProps<'select'>) {
  return (
    <select
      className={cn(
        'box-border h-10 min-w-0 rounded-xl border border-border2 bg-surface px-3 text-sm text-foreground disabled:opacity-50',
        className,
      )}
      {...props}
    />
  )
}
