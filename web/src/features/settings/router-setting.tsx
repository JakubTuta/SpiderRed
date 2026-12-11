import { useId, useState, type SyntheticEvent } from 'react'

import type { RouterStatus } from '@/api/generated/RouterStatus'
import { Button } from '@/components/kit/button'
import { TextField } from '@/components/kit/controls'
import { GlossaryTip, HelpTip } from '@/components/kit/help-tip'
import { AdminLock, Notice } from '@/components/kit/messages'
import { Modal } from '@/components/kit/modal'
import { ErrorState, LoadingRows } from '@/components/kit/states'

import { routerSentence } from './router-text'
import { SettingRow } from './setting-row'
import { useConnectRouter, useForgetRouter, useRouterStatus } from './use-router'

/**
 * The advanced choice to let SpiderRed read the list of devices from the router (ADR-035). It
 * only reads. Few routers allow it, so the row says what it needs and what to expect.
 */
export function RouterSetting() {
  const status = useRouterStatus()

  if (status.isPending) {
    return (
      <SettingRow icon="router" title="Read my router">
        <LoadingRows count={1} />
      </SettingRow>
    )
  }
  if (status.isError) {
    return (
      <SettingRow
        icon="router"
        title="Read my router"
        below={<ErrorState message={status.error.message} onRetry={() => void status.refetch()} />}
      />
    )
  }
  return <RouterRow status={status.data} />
}

function RouterRow({ status }: { status: RouterStatus }) {
  const forget = useForgetRouter()
  const connected = status.state !== 'notConnected' && status.state !== 'needsService'
  const canTry = status.canChange && status.state !== 'needsService'

  return (
    <SettingRow
      icon="router"
      title={
        <span className="inline-flex items-center gap-1.5">
          Read my router
          <GlossaryTip term="router-reading" />
        </span>
      }
      control={
        <div className="flex flex-wrap gap-2.5">
          {canTry ? <ConnectButton status={status} /> : null}
          {canTry && connected ? (
            <Button
              size="sm"
              disabled={forget.isPending}
              onClick={() => {
                forget.mutate()
              }}
            >
              Forget this router
            </Button>
          ) : null}
        </div>
      }
      below={
        <div className="flex flex-col gap-2.5">
          {status.state === 'notConnected' ? <NotConnectedNote status={status} /> : null}
          {!status.canChange && status.state !== 'needsService' ? (
            <AdminLock className="text-text2" />
          ) : null}
          {forget.isError ? (
            <Notice tone="warn" role="alert" title="We could not forget the router">
              {forget.error.message}
            </Notice>
          ) : null}
        </div>
      }
    >
      <span role="status">{routerSentence(status)}</span> Asks your router which devices are
      connected, and whether each one is on a cable or on Wi-Fi. SpiderRed only reads. It never
      changes your router.
    </SettingRow>
  )
}

/** What SpiderRed knows about the router before anything is connected. */
function NotConnectedNote({ status }: { status: RouterStatus }) {
  return (
    <p className="text-sm text-muted-foreground">
      {status.maker === null ? '' : `Your router is made by ${status.maker}. `}
      {status.suggested === null
        ? 'SpiderRed can read routers made by Halny. Many routers keep this closed, and some internet providers lock it.'
        : 'SpiderRed knows how to read this kind of router. You need its user name and password. Many internet providers keep them to themselves.'}
    </p>
  )
}

function ConnectButton({ status }: { status: RouterStatus }) {
  const [open, setOpen] = useState(false)
  const label =
    status.state === 'wrongPassword' || status.state === 'secretUnreadable'
      ? 'Connect again…'
      : 'Connect…'
  return (
    <>
      <Button
        size="sm"
        onClick={() => {
          setOpen(true)
        }}
      >
        {label}
      </Button>
      {/* Mounted again each time the window opens, so the form starts empty. */}
      {open ? (
        <ConnectForm
          status={status}
          onClose={() => {
            setOpen(false)
          }}
        />
      ) : null}
    </>
  )
}

function ConnectForm({ status, onClose }: { status: RouterStatus; onClose: () => void }) {
  const id = useId()
  const connect = useConnectRouter()
  const [user, setUser] = useState('')
  const [password, setPassword] = useState('')
  const hint = status.userHint !== null && status.passwordHint !== null ? status : null

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    connect.mutate(
      { connector: 'halny', user, password },
      {
        onSuccess: () => {
          setPassword('')
          onClose()
        },
      },
    )
  }

  return (
    <Modal
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
      title="Connect your router"
      description="SpiderRed asks the router once, to see whether the user name and password work. It keeps them only if the router accepts them."
    >
      <form onSubmit={handleSubmit} className="flex flex-col gap-4">
        <p className="text-sm">
          Kind of router: <span className="font-semibold">Halny</span>, also sold under the name
          Fibrain.
        </p>

        <div className="flex flex-col gap-1.5">
          <label htmlFor={`${id}-user`} className="text-sm font-semibold">
            User name
          </label>
          <TextField
            id={`${id}-user`}
            value={user}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => {
              setUser(event.target.value)
            }}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <label htmlFor={`${id}-password`} className="text-sm font-semibold">
            Password
          </label>
          <TextField
            id={`${id}-password`}
            type="password"
            value={password}
            autoComplete="off"
            onChange={(event) => {
              setPassword(event.target.value)
            }}
          />
        </div>

        {hint === null ? null : (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="self-start"
            onClick={() => {
              setUser(hint.userHint ?? '')
              setPassword(hint.passwordHint ?? '')
            }}
          >
            Fill in the usual login for Halny
          </Button>
        )}

        <p role="note" className="text-sm leading-relaxed text-muted-foreground">
          SpiderRed locks the password, so only its background helper can open it. You can forget it
          at any time. The router is asked over your home network without a lock, so another device
          at home could read the login while it travels.{' '}
          <HelpTip label="What does this mean?">
            Most routers speak this way inside the home. The messages never leave your home network.
            If you do not trust the other devices at home, do not connect the router.
          </HelpTip>
        </p>

        {connect.isError ? (
          <Notice tone="warn" role="alert">
            {connect.error.message}
          </Notice>
        ) : null}

        <div className="flex flex-wrap justify-end gap-3">
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={connect.isPending || user.trim() === '' || password === ''}
          >
            {connect.isPending ? 'Asking the router…' : 'Connect'}
          </Button>
        </div>
      </form>
    </Modal>
  )
}
