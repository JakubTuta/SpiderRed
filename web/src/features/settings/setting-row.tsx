import type { ReactNode } from 'react'

import type { Settings } from '@/api/generated/Settings'
import { OnOffSwitch } from '@/components/kit/controls'
import { Tile } from '@/components/kit/labels'
import { Notice } from '@/components/kit/messages'
import { Row } from '@/components/kit/surfaces'
import type { IconName } from '@/components/kit/icon'

import { useUpdateSettings } from './use-settings'

/** One row of a settings card: a name, a line about it, and the control on the right. */
export function SettingRow({
  title,
  icon,
  children,
  control,
  below,
}: {
  title: ReactNode
  /** An icon tile before the name, for the rows of "Advanced". */
  icon?: IconName
  /** The line under the name. */
  children?: ReactNode
  control?: ReactNode
  /** Something that spans the row under the text, such as an error. */
  below?: ReactNode
}) {
  return (
    <Row className="flex-wrap px-[26px] py-4">
      {icon ? <Tile icon={icon} size={40} tone="brand" /> : null}
      <div className="flex min-w-[240px] flex-1 flex-col gap-0.5">
        <span className="font-semibold">{title}</span>
        {children ? (
          <span className="text-sm leading-relaxed text-muted-foreground">{children}</span>
        ) : null}
      </div>
      {control}
      {below ? <div className="w-full">{below}</div> : null}
    </Row>
  )
}

type SwitchField = {
  [K in keyof Settings]: Settings[K] extends boolean ? K : never
}[keyof Settings]

/** A row with an on/off switch for one yes-or-no setting. It saves at once. */
export function SwitchSetting({
  settings,
  field,
  label,
  children,
}: {
  settings: Settings
  field: SwitchField
  label: string
  children: ReactNode
}) {
  const update = useUpdateSettings()
  // While a change is being saved, show the new choice right away.
  const on = update.isPending ? (update.variables[field] ?? settings[field]) : settings[field]

  return (
    <SettingRow
      title={label}
      control={
        <OnOffSwitch
          checked={on}
          showWord
          label={label}
          disabled={update.isPending}
          onCheckedChange={(checked) => {
            update.mutate({ [field]: checked })
          }}
        />
      }
      below={
        update.isError ? (
          <Notice tone="warn" role="alert" title="We could not save this">
            {update.error.message}
          </Notice>
        ) : null
      }
    >
      {children}
    </SettingRow>
  )
}
