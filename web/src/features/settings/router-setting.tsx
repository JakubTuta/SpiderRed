import { useId, useState, type SyntheticEvent } from 'react'

import type { RouterStatus } from '@/api/generated/RouterStatus'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { HelpTip } from '@/components/layout/help-tip'
import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

import { routerIsRelevant, routerSentence } from './router-text'
import { useConnectRouter, useForgetRouter, useRouterStatus } from './use-router'

/**
 * The advanced choice to let SpiderRed read the list of devices from the router (ADR-035). It
 * only reads. Few routers allow it, so the card says what it needs and what to expect.
 */
export function RouterSetting() {
  const status = useRouterStatus()
  const [more, setMore] = useState(false)

  if (status.isSuccess && !routerIsRelevant(status.data) && !more) {
    return (
      <Button
        variant="ghost"
        size="sm"
        aria-expanded={false}
        onClick={() => {
          setMore(true)
        }}
      >
        More: read my router
      </Button>
    )
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2 text-base">
          Read my router
          <Badge variant="secondary">Advanced</Badge>
          <GlossaryTip term="router-reading" />
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          Asks your router which devices are connected, and whether each one is on a cable or on
          Wi-Fi. SpiderRed only reads. It never changes your router.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        {status.isPending ? <LoadingRows count={1} /> : null}
        {status.isError ? (
          <ErrorState message={status.error.message} onRetry={() => void status.refetch()} />
        ) : null}
        {status.isSuccess ? <RouterBody status={status.data} /> : null}
      </CardContent>
    </Card>
  )
}

function RouterBody({ status }: { status: RouterStatus }) {
  const forget = useForgetRouter()
  const connected = status.state !== 'notConnected' && status.state !== 'needsService'
  const canTry = status.canChange && status.state !== 'needsService'

  return (
    <>
      <p role="status" className="text-sm font-medium">
        {routerSentence(status)}
      </p>
      {status.state === 'notConnected' ? <NotConnectedNote status={status} /> : null}
      {!status.canChange && status.state !== 'needsService' ? (
        <p role="note" className="text-sm text-muted-foreground">
          Only a Windows administrator can connect or forget a router. You can look at everything.
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {canTry ? <ConnectDialog status={status} /> : null}
        {canTry && connected ? (
          <Button
            variant="outline"
            size="sm"
            disabled={forget.isPending}
            onClick={() => {
              forget.mutate()
            }}
          >
            Forget the router
          </Button>
        ) : null}
      </div>
      {forget.isError ? (
        <Alert variant="destructive">
          <AlertTitle>We could not forget the router</AlertTitle>
          <AlertDescription>{forget.error.message}</AlertDescription>
        </Alert>
      ) : null}
    </>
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

function ConnectDialog({ status }: { status: RouterStatus }) {
  const [open, setOpen] = useState(false)
  const label =
    status.state === 'wrongPassword' || status.state === 'secretUnreadable'
      ? 'Connect again…'
      : 'Connect…'
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm">
          {label}
        </Button>
      </DialogTrigger>
      <DialogContent>
        {/* Mounted again each time the dialog opens, so the form starts empty. */}
        <ConnectForm
          status={status}
          onClose={() => {
            setOpen(false)
          }}
        />
      </DialogContent>
    </Dialog>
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
    <form onSubmit={handleSubmit} className="space-y-4">
      <DialogHeader>
        <DialogTitle>Connect your router</DialogTitle>
        <DialogDescription>
          SpiderRed asks the router once, to see whether the user name and password work. It keeps
          them only if the router accepts them.
        </DialogDescription>
      </DialogHeader>

      <p className="text-sm">
        Kind of router: <span className="font-medium">Halny</span>, also sold under the name
        Fibrain.
      </p>

      <div className="space-y-2">
        <Label htmlFor={`${id}-user`}>User name</Label>
        <Input
          id={`${id}-user`}
          value={user}
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => {
            setUser(event.target.value)
          }}
        />
      </div>
      <div className="space-y-2">
        <Label htmlFor={`${id}-password`}>Password</Label>
        <Input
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
          onClick={() => {
            setUser(hint.userHint ?? '')
            setPassword(hint.passwordHint ?? '')
          }}
        >
          Fill in the usual login for Halny
        </Button>
      )}

      <p role="note" className="text-sm text-muted-foreground">
        SpiderRed locks the password, so only its background helper can open it. You can forget it
        at any time. The router is asked over your home network without a lock, so another device at
        home could read the login while it travels.{' '}
        <HelpTip label="What does this mean?">
          Most routers speak this way inside the home. The messages never leave your home network.
          If you do not trust the other devices at home, do not connect the router.
        </HelpTip>
      </p>

      {connect.isError ? (
        <p role="alert" className="text-sm text-destructive">
          {connect.error.message}
        </p>
      ) : null}

      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={connect.isPending || user.trim() === '' || password === ''}>
          {connect.isPending ? 'Asking the router…' : 'Connect'}
        </Button>
      </DialogFooter>
    </form>
  )
}
