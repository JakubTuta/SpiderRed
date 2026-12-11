import { useState } from 'react'

import { rememberWelcomeSeen, welcomeSeen } from '@/lib/screen-flags'

import { WelcomeDialog } from './welcome-dialog'

/** Shows the welcome the first time this Windows user opens SpiderRed. Closing it counts as seen. */
export function FirstRunWelcome() {
  const [open, setOpen] = useState(() => !welcomeSeen())

  return (
    <WelcomeDialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) rememberWelcomeSeen()
      }}
    />
  )
}
