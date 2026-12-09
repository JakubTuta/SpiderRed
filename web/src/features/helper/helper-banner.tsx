import { useHelperStatus } from './use-helper-status'

/** Says so when the background helper stopped. The data below is old until it is back. */
export function HelperBanner() {
  const status = useHelperStatus()
  if (status.data !== 'stopped') return null
  return (
    <p
      role="status"
      className="mb-4 rounded-md border border-amber-600/40 bg-amber-50 px-3 py-2 text-sm text-amber-950 dark:bg-amber-950/30 dark:text-amber-100"
    >
      <strong className="font-medium">SpiderRed&apos;s background helper is not running.</strong>{' '}
      What you see may be old. Windows usually starts the helper again within a minute, and this
      page updates by itself when it is back. If you stopped it yourself, start the service called
      SpiderRed, or restart this PC.
    </p>
  )
}
