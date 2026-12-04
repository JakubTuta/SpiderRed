import type { DeviceLink } from '@/api/generated/DeviceLink'

/** The word for a Wi-Fi signal in dBm, or `null` when the router does not say. */
export function signalWords(dbm: number | null): string | null {
  if (dbm === null) return null
  if (dbm >= -55) return 'strong signal'
  if (dbm >= -67) return 'good signal'
  if (dbm >= -75) return 'weak signal'
  return 'very weak signal'
}

/** How a device is connected, in a few plain words: "By cable" or "Wi-Fi 5 GHz, strong signal". */
export function linkSentence(link: DeviceLink): string {
  if (link.kind === 'wired') {
    return link.port === null ? 'By cable' : `By cable, router port ${link.port}`
  }
  const band = link.band === 'ghz5' ? '5 GHz' : '2.4 GHz'
  const signal = signalWords(link.signalDbm)
  return signal === null ? `Wi-Fi ${band}` : `Wi-Fi ${band}, ${signal}`
}
