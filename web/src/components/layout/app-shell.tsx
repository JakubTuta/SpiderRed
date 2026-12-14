import { useRouter, useRouterState } from '@tanstack/react-router'
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react'

import { ToastProvider } from '@/components/kit/toast'
import { TooltipProvider } from '@/components/ui/tooltip'
import { listenForOpenPage } from '@/lib/open-page'
import { rememberSlimMenu, savedSlimMenu } from '@/lib/screen-flags'

import { Sidebar } from './sidebar'
import { StatusBar } from './status-bar'

const NARROW = '(max-width: 899px)'

function subscribeNarrow(listener: () => void): () => void {
  const query = window.matchMedia(NARROW)
  query.addEventListener('change', listener)
  return () => {
    query.removeEventListener('change', listener)
  }
}

/** Whether the window is narrow enough for the slim menu: under 900 px. */
function useNarrow(): boolean {
  return useSyncExternalStore(subscribeNarrow, () => window.matchMedia(NARROW).matches)
}

/**
 * Page frame: the main menu on the side, the page in the middle and the status bar at the
 * bottom. The menu is slim in a narrow window, unless the person chose otherwise.
 */
export function AppShell({ children, live = true }: { children: ReactNode; live?: boolean }) {
  const narrow = useNarrow()
  const [chosen, setChosen] = useState<boolean | null>(() => savedSlimMenu())
  const slim = chosen ?? narrow
  const main = useRef<HTMLElement>(null)
  const path = useRouterState({ select: (state) => state.location.pathname })
  const router = useRouter()

  // A new page starts at the top.
  useEffect(() => {
    main.current?.scrollTo(0, 0)
  }, [path])

  // The desktop app asks for a page when a notification is clicked.
  useEffect(
    () =>
      listenForOpenPage((page) => {
        router.history.push(page)
      }),
    [router],
  )

  return (
    <TooltipProvider>
      <ToastProvider>
        <div className="flex h-screen flex-col overflow-hidden bg-background text-foreground">
          <div className="flex min-h-0 flex-1">
            <Sidebar
              slim={slim}
              onToggle={() => {
                rememberSlimMenu(!slim)
                setChosen(!slim)
              }}
            />
            <main ref={main} className="min-w-0 flex-1 overflow-y-auto">
              {children}
            </main>
          </div>
          <StatusBar live={live} />
        </div>
      </ToastProvider>
    </TooltipProvider>
  )
}
