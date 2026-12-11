import { useState } from 'react'

import { Button } from '@/components/kit/button'
import type { IconName } from '@/components/kit/icon'

import { NewRuleModal, type RulePreset } from './new-rule-modal'

/** A button that opens the new rule window, with what the rule is about already filled in. */
export function RuleButton({
  preset,
  label,
  ariaLabel,
  variant = 'secondary',
  size = 'sm',
  icon,
}: {
  preset: RulePreset | null
  label: string
  ariaLabel?: string
  variant?: 'primary' | 'secondary' | 'ghost'
  size?: 'md' | 'sm'
  icon?: IconName
}) {
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button
        size={size}
        icon={icon}
        variant={variant}
        aria-label={ariaLabel}
        onClick={() => {
          setOpen(true)
        }}
      >
        {label}
      </Button>
      <NewRuleModal open={open} onOpenChange={setOpen} preset={preset} />
    </>
  )
}
