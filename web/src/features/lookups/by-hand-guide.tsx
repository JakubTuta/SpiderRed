import { useState, type ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { useNetwork } from '@/features/network/use-network'

import { type StaticValues, staticValues } from './static-address'

/** One kind of device and what to tap on it, in plain steps. */
interface HandGuide {
  id: string
  label: string
  steps: (address: string, backup: string, fixed: StaticValues) => ReactNode[]
  /** Something to know that is not a step. */
  note?: string
}

function Address({ children }: { children: string }) {
  return <code className="font-mono font-medium">{children}</code>
}

/** The devices the guide knows how to set up by hand. */
const HAND_GUIDES: HandGuide[] = [
  {
    id: 'windows',
    label: 'Windows PC',
    steps: (address, backup) => [
      'Open Settings, then Network & internet.',
      'Pick Wi-Fi (or Ethernet), then your home network.',
      'Next to "DNS server assignment" press Edit, and choose Manual.',
      'Switch on IPv4.',
      <>
        Type <Address>{address}</Address> as the preferred DNS, and <Address>{backup}</Address> as
        the alternate DNS. Save.
      </>,
    ],
  },
  {
    id: 'android',
    label: 'Android phone or tablet',
    steps: (address, backup, fixed) => [
      'Open Settings, then Network & internet, then Wi-Fi.',
      'Press the gear next to your home network, then the pencil to edit it.',
      'Open the advanced options and set "IP settings" to Static.',
      <>
        Android has no setting for the name server alone, so give the phone a fixed address too. IP
        address:{' '}
        {fixed.suggested ? (
          <Address>{fixed.suggested}</Address>
        ) : (
          'one that no other device uses, near the end of the range'
        )}
        . Router: {fixed.router ? <Address>{fixed.router}</Address> : "your router's address"}.
        Network prefix length:{' '}
        {fixed.prefix === null ? 'the same as this PC' : <Address>{String(fixed.prefix)}</Address>}.
      </>,
      <>
        Type <Address>{address}</Address> as DNS 1 and <Address>{backup}</Address> as DNS 2. Save.
      </>,
      'Go back to Network & internet and set Private DNS to Off. While it is on, the phone asks its own name server and not this PC.',
    ],
    note: 'Pick an address that your router does not hand out. If two devices share an address, one of them loses its connection. Routers usually start with the low numbers, so a high one is safer. Some Android versions call these steps by other names. If you cannot find "IP settings", look for "Advanced" under your Wi-Fi network.',
  },
  {
    id: 'iphone',
    label: 'iPhone or iPad',
    steps: (address, backup) => [
      'Open Settings, then Wi-Fi.',
      'Press the (i) next to your home network.',
      'Press Configure DNS, then Manual.',
      'Remove the servers that are listed, then press Add Server.',
      <>
        Add <Address>{address}</Address>, then add <Address>{backup}</Address>. Save.
      </>,
    ],
  },
  {
    id: 'mac',
    label: 'Mac',
    steps: (address, backup) => [
      'Open System Settings, then Network.',
      'Pick Wi-Fi (or Ethernet), then press Details next to your home network.',
      'Open DNS in the list.',
      <>
        Press + and add <Address>{address}</Address>, then press + and add{' '}
        <Address>{backup}</Address>. Press OK.
      </>,
    ],
  },
  {
    id: 'other',
    label: 'TV, game console or other',
    steps: (address, backup) => [
      "Open the device's network settings.",
      'Look for a setting called DNS, and choose manual (not automatic).',
      <>
        Type <Address>{address}</Address> as the first DNS and <Address>{backup}</Address> as the
        second one.
      </>,
    ],
    note: 'Many TVs and consoles have no DNS setting. SpiderRed cannot reach those without a router that lets you change it.',
  },
]

/**
 * What to do on each device when the router does not let you change the name server. It is the
 * same setting, set on the device instead of the router (ADR-034).
 */
export function ByHandGuide({ address, backup }: { address: string; backup: string }) {
  const network = useNetwork()
  const fixed = staticValues(network.data?.gatewayIp ?? null, network.data?.subnet ?? null)
  const [picked, setPicked] = useState<string>(HAND_GUIDES[0]?.id ?? '')
  const guide = HAND_GUIDES.find((item) => item.id === picked) ?? HAND_GUIDES[0]
  if (!guide) return null

  return (
    <div className="space-y-3 rounded-md border p-3">
      <p className="text-muted-foreground">
        Many routers from internet providers do not allow it. You can still set the name server by
        hand on each device that you want SpiderRed to see or block. A device you do not change
        keeps asking its own name server.
      </p>
      <div role="group" aria-label="Which device" className="flex flex-wrap gap-2">
        {HAND_GUIDES.map((item) => (
          <Button
            key={item.id}
            variant={item.id === guide.id ? 'default' : 'outline'}
            size="sm"
            aria-pressed={item.id === guide.id}
            onClick={() => {
              setPicked(item.id)
            }}
          >
            {item.label}
          </Button>
        ))}
      </div>
      <ol aria-label={`Steps for ${guide.label}`} className="list-decimal space-y-2 pl-5">
        {guide.steps(address, backup, fixed).map((step, index) => (
          // The steps never change order, so the position is a stable key.
          <li key={index}>{step}</li>
        ))}
      </ol>
      {guide.note ? <p className="text-muted-foreground">{guide.note}</p> : null}
      <ul className="list-disc space-y-1 pl-5 text-muted-foreground">
        <li>
          This PC has to be on, and its network has to be private in Windows, or the device gets no
          answer and falls back to the backup.
        </li>
        <li>
          Set it again for every Wi-Fi network the device uses at home, and change it back to
          automatic to undo it.
        </li>
        <li>A phone that changes its address for privacy may show up as a new device.</li>
      </ul>
    </div>
  )
}
