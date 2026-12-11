import type { Device } from '@/api/generated/Device'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import type { RulePreview } from '@/api/generated/RulePreview'
import { formatBytes, plural } from '@/lib/format'

/** The names in a text that a person typed: separated by commas, spaces or new lines. */
export function parseNames(text: string): string[] {
  return text.split(/[\s,;]+/).filter((name) => name !== '')
}

/** What a program did last week, in a sentence. */
export function programPreviewSentence(preview: RulePreview): string {
  if (preview.bytesLastWeek === null || preview.daysSeen === 0) {
    return 'SpiderRed saw nothing from this program in the last week.'
  }
  return `In the last week it used ${formatBytes(preview.bytesLastWeek)} on ${plural(preview.daysSeen, 'day')}.`
}

/** What a device asked for last week, in a sentence. */
export function devicePreviewSentence(preview: RulePreview, name: string): string {
  if (preview.lookupsLastWeek === null) {
    return `SpiderRed cannot say how often ${name} was online last week. The home name server was not listening.`
  }
  if (preview.lookupsLastWeek === 0) {
    return `${name} did not ask this PC for any website in the last week.`
  }
  return `In the last week ${name} asked this PC for websites ${plural(preview.lookupsLastWeek, 'time')}, on ${plural(preview.daysSeen, 'day')}.`
}

/** What the devices asked for last week, in a sentence. */
export function websitesPreviewSentence(preview: RulePreview): string {
  if (preview.lookupsLastWeek === null) {
    return 'SpiderRed cannot say how often these names were asked for last week. The home name server was not listening.'
  }
  if (preview.lookupsLastWeek === 0) {
    return 'No device asked for these names in the last week.'
  }
  return `In the last week devices asked for these names ${plural(preview.lookupsLastWeek, 'time')}, on ${plural(preview.daysSeen, 'day')}.`
}

/** Whether a device is online and does not ask this PC for names, so a block would do nothing. */
export function doesNotAskThisPc(sensor: DnsSensorStatus | undefined, device: Device): boolean {
  if (sensor === undefined || sensor.state === 'off') return false
  return sensor.coverage.notUsing.some((other) => other.id === device.id)
}
