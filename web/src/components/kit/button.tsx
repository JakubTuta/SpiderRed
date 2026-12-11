import { Link, type LinkProps } from '@tanstack/react-router'
import { cva, type VariantProps } from 'class-variance-authority'
import { Slot } from 'radix-ui'
import type { ComponentProps, ReactNode } from 'react'

import { cn } from '@/lib/utils'

import { Icon, type IconName } from './icon'

export const buttonStyles = cva(
  'inline-flex shrink-0 items-center justify-center gap-2 border font-medium whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-50',
  {
    variants: {
      variant: {
        primary: 'border-brand bg-brand font-semibold text-on-brand hover:bg-brand-hover',
        secondary: 'border-border2 bg-surface text-foreground hover:bg-hover',
        ghost: 'border-transparent bg-transparent text-foreground hover:bg-hover',
      },
      size: {
        md: 'h-10 rounded-xl px-4 text-sm',
        sm: 'h-[34px] rounded-[10px] px-3 text-[13px]',
      },
    },
    defaultVariants: { variant: 'secondary', size: 'md' },
  },
)

type ButtonProps = Omit<ComponentProps<'button'>, 'aria-label'> &
  VariantProps<typeof buttonStyles> & {
    /** Draws the icon before the label. */
    icon?: IconName
    asChild?: boolean
  } & (
    | { iconOnly?: false; 'aria-label'?: string }
    // An icon-only button has no text, so it must say what it does.
    | { iconOnly: true; 'aria-label': string }
  )

/** The one button. Primary is the brand fill with dark text, because light red cannot carry white. */
export function Button({
  variant,
  size,
  icon,
  iconOnly,
  asChild,
  className,
  children,
  type = 'button',
  ...props
}: ButtonProps) {
  const Comp = asChild ? Slot.Root : 'button'
  return (
    <Comp
      type={asChild ? undefined : type}
      className={cn(
        buttonStyles({ variant, size }),
        iconOnly && (size === 'sm' ? 'w-[34px] px-0' : 'w-10 px-0'),
        className,
      )}
      {...props}
    >
      {asChild ? (
        children
      ) : (
        <>
          {icon ? <Icon name={icon} size={size === 'sm' ? 16 : 18} /> : null}
          {children}
        </>
      )}
    </Comp>
  )
}

export const linkStyles =
  'inline-flex items-center gap-1.5 whitespace-nowrap text-sm font-semibold text-brand-text hover:underline'

/** A link in the brand text colour. It goes to another page. */
export function TextLink({
  className,
  children,
  arrow,
  ...props
}: LinkProps & { className?: string; children?: ReactNode; arrow?: boolean }) {
  return (
    <Link className={cn(linkStyles, className)} {...props}>
      {children}
      {arrow ? <Icon name="arrow" size={16} /> : null}
    </Link>
  )
}

/** A button that looks like a link. It does something on this page. */
export function LinkButton({ className, type = 'button', ...props }: ComponentProps<'button'>) {
  return (
    <button type={type} className={cn(linkStyles, 'bg-transparent p-0', className)} {...props} />
  )
}
