import { AlertDialog, Dialog } from 'radix-ui'
import type { ReactNode } from 'react'

import { cn } from '@/lib/utils'

import { Button, buttonStyles } from './button'
import { Icon } from './icon'

/** The little bar of "step N of M". The current and earlier steps are filled. */
export function StepBar({ step, of }: { step: number; of: number }) {
  return (
    <div
      role="progressbar"
      aria-label="Step"
      aria-valuemin={1}
      aria-valuemax={of}
      aria-valuenow={step}
      aria-valuetext={`Step ${String(step)} of ${String(of)}`}
      className="flex gap-2"
    >
      {Array.from({ length: of }, (_, index) => (
        <span
          key={index}
          className={cn('h-[5px] flex-1 rounded-full bg-track', index < step && 'bg-brand-text')}
        />
      ))}
    </div>
  )
}

const OVERLAY =
  'fixed inset-0 z-50 bg-overlay data-[state=open]:animate-in data-[state=open]:fade-in-0'
const PANEL =
  'fixed top-1/2 left-1/2 z-50 box-border flex max-h-[calc(100vh-48px)] w-[min(620px,calc(100vw-48px))] -translate-x-1/2 -translate-y-1/2 flex-col gap-5 overflow-auto rounded-3xl border border-border bg-surface p-7 shadow-pop outline-none data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-95'

/** A window on top of the page, with a title, an optional "step N of M" and a close button. */
export function Modal({
  open,
  onOpenChange,
  title,
  description,
  step,
  steps,
  footer,
  children,
  wide,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  description?: ReactNode
  /** The current step, from 1, when the window walks through steps. */
  step?: number
  steps?: number
  footer?: ReactNode
  children: ReactNode
  wide?: boolean
}) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay className={OVERLAY} />
        <Dialog.Content className={cn(PANEL, wide && 'w-[min(760px,calc(100vw-48px))]')}>
          {step !== undefined && steps !== undefined ? (
            <div className="flex flex-col gap-2">
              <p className="text-[13px] font-semibold text-muted-foreground">
                Step {step} of {steps}
              </p>
              <StepBar step={step} of={steps} />
            </div>
          ) : null}
          <div className="flex items-start justify-between gap-4">
            <div className="min-w-0">
              <Dialog.Title className="text-2xl leading-tight font-semibold tracking-tight">
                {title}
              </Dialog.Title>
              {description ? (
                <Dialog.Description className="mt-1.5 leading-relaxed text-muted-foreground">
                  {description}
                </Dialog.Description>
              ) : (
                <Dialog.Description className="sr-only">{title}</Dialog.Description>
              )}
            </div>
            <Dialog.Close asChild>
              <Button
                variant="ghost"
                iconOnly
                icon="x"
                aria-label="Close"
                className="-mt-1 -mr-2"
              />
            </Dialog.Close>
          </div>
          <div className="flex flex-col gap-4">{children}</div>
          {footer ? (
            <div className="flex flex-wrap items-center justify-end gap-3">{footer}</div>
          ) : null}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

/** Asks "are you sure?" before something that cannot be undone. Focus starts on Cancel. */
export function ConfirmDialog({
  open,
  onOpenChange,
  title,
  children,
  confirmLabel,
  onConfirm,
  cancelLabel = 'Cancel',
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  children: ReactNode
  confirmLabel: string
  onConfirm: () => void
  cancelLabel?: string
}) {
  return (
    <AlertDialog.Root open={open} onOpenChange={onOpenChange}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={OVERLAY} />
        <AlertDialog.Content className={cn(PANEL, 'w-[min(480px,calc(100vw-48px))]')}>
          <div className="flex items-start gap-3">
            <Icon name="warn" size={24} className="mt-0.5 text-warn" />
            <div>
              <AlertDialog.Title className="text-xl font-semibold tracking-tight">
                {title}
              </AlertDialog.Title>
              <AlertDialog.Description className="mt-1.5 leading-relaxed text-muted-foreground">
                {children}
              </AlertDialog.Description>
            </div>
          </div>
          <div className="flex flex-wrap justify-end gap-3">
            <AlertDialog.Cancel className={buttonStyles({ variant: 'secondary' })}>
              {cancelLabel}
            </AlertDialog.Cancel>
            <AlertDialog.Action
              className={buttonStyles({ variant: 'primary' })}
              onClick={onConfirm}
            >
              {confirmLabel}
            </AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  )
}
