import { getRouteApi } from '@tanstack/react-router'
import { useState } from 'react'

import type { Device } from '@/api/generated/Device'
import { Segmented } from '@/components/kit/controls'
import { EmptyState, ErrorState, LoadingRows } from '@/components/kit/states'
import { Card, PageColumn } from '@/components/kit/surfaces'
import { useNow } from '@/lib/use-now'

import { DeviceRows } from './device-list'
import { DeviceMap } from './device-map'
import { DevicePanel, GroupPanel, OverviewPanel } from './device-panel'
import { layoutMap, type MapNode } from './map-layout'
import { isNewDevice } from './new-devices'
import { useDevices } from './use-devices'

const route = getRouteApi('/devices/')

/** Everything SpiderRed has seen on the network, as a map or a list, with a panel on the side. */
export function DevicesPage() {
  const devices = useDevices()
  const now = useNow()
  const { view = 'map', filter = 'all', sel } = route.useSearch()
  const navigate = route.useNavigate()
  const [search, setSearch] = useState('')
  const [groupKey, setGroupKey] = useState<string | null>(null)

  const list = devices.data ?? []
  const selected = list.find((device) => device.id === sel) ?? null
  const layout = layoutMap(list, {
    isNew: (device) => isNewDevice(device, now),
    pinned: selected?.id ?? null,
  })
  const openGroup = layout.nodes.find((node) => node.key === groupKey && node.type === 'group')
  const online = list.filter((device) => device.online).length

  const pick = (device: Device | null) => {
    setGroupKey(null)
    void navigate({
      search: (previous) => ({ ...previous, sel: device?.id }),
      replace: true,
    })
  }
  const pickNode = (node: MapNode) => {
    if (node.type === 'group') {
      if (groupKey === node.key) {
        setGroupKey(null)
      } else {
        setGroupKey(node.key)
        void navigate({ search: (previous) => ({ ...previous, sel: undefined }), replace: true })
      }
      return
    }
    const device = node.devices[0]
    pick(device === undefined || device.id === selected?.id ? null : device)
  }
  const mapSelected =
    openGroup?.key ??
    layout.nodes.find((node) => node.devices.some((device) => device.id === selected?.id))?.key ??
    null

  return (
    <PageColumn wide>
      <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
        <Card className="flex min-w-0 flex-col gap-5 p-7">
          <header className="flex flex-wrap items-start justify-between gap-4">
            <div className="min-w-0 flex-1 basis-72">
              <h1 className="text-[32px] leading-[1.15] font-semibold tracking-tight">Devices</h1>
              <p className="mt-2 text-sm leading-relaxed text-muted-foreground">
                {devices.isSuccess
                  ? `${String(list.length)} known · ${String(online)} online. Closer to the middle means connected by cable.`
                  : 'Phones, TVs, computers and other things connected to your network.'}
              </p>
            </div>
            <Segmented
              label="Show devices as"
              value={view}
              onChange={(next) => {
                void navigate({
                  search: (previous) => ({ ...previous, view: next === 'map' ? undefined : next }),
                  replace: true,
                })
              }}
              options={[
                { value: 'map', label: 'Map' },
                { value: 'list', label: 'List' },
              ]}
            />
          </header>

          {devices.isPending ? <LoadingRows /> : null}
          {devices.isError ? (
            <ErrorState message={devices.error.message} onRetry={() => void devices.refetch()} />
          ) : null}
          {devices.isSuccess && list.length === 0 ? (
            <EmptyState title="No devices yet">
              Devices appear here as soon as this PC connects to your network.
            </EmptyState>
          ) : null}
          {devices.isSuccess && list.length > 0 ? (
            view === 'map' ? (
              <DeviceMap
                nodes={layout.nodes}
                selectedKey={mapSelected}
                now={now}
                onSelect={pickNode}
                onShowList={() => {
                  void navigate({
                    search: (previous) => ({ ...previous, view: 'list', filter: undefined }),
                    replace: true,
                  })
                }}
              />
            ) : (
              <DeviceRows
                devices={list}
                filter={filter}
                onFilter={(next) => {
                  void navigate({
                    search: (previous) => ({
                      ...previous,
                      filter: next === 'all' ? undefined : next,
                    }),
                    replace: true,
                  })
                }}
                search={search}
                onSearch={setSearch}
                selectedId={selected?.id ?? null}
                now={now}
                onSelect={(device) => {
                  pick(device.id === selected?.id ? null : device)
                }}
              />
            )
          ) : null}
        </Card>

        <aside aria-label="About the picked device" className="min-w-0 lg:sticky lg:top-8">
          {selected !== null ? (
            <DevicePanel
              device={selected}
              now={now}
              onClose={() => {
                pick(null)
              }}
            />
          ) : openGroup !== undefined ? (
            <GroupPanel
              node={openGroup}
              now={now}
              onPick={pick}
              onClose={() => {
                setGroupKey(null)
              }}
            />
          ) : (
            <OverviewPanel devices={list} now={now} onPick={pick} />
          )}
        </aside>
      </div>
    </PageColumn>
  )
}
