import type { Rule } from '@/api/generated/Rule'

/** The rule that blocks `deviceId`, if there is one. */
export function deviceRuleOf(rules: readonly Rule[] | undefined, deviceId: number): Rule | null {
  return (
    rules?.find((rule) => rule.subject.kind === 'device' && rule.subject.deviceId === deviceId) ??
    null
  )
}
