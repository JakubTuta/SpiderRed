import { createContext, useContext, useEffect, useState, type ReactNode } from 'react'

import { Button } from './button'

interface ToastOptions {
  /** Shows an Undo button that runs this. */
  onUndo?: () => void
}

type Toast = ToastOptions & { id: number; message: string }

type ShowToast = (message: string, options?: ToastOptions) => void

const ToastContext = createContext<ShowToast | null>(null)

const SHOW_MS = 6000

/** Gives every page `useToast()`. It shows one message at a time, with an optional Undo. */
export function ToastProvider({ children }: { children: ReactNode }) {
  const [toast, setToast] = useState<Toast | null>(null)

  useEffect(() => {
    if (!toast) return
    const timer = window.setTimeout(() => {
      setToast(null)
    }, SHOW_MS)
    return () => {
      window.clearTimeout(timer)
    }
  }, [toast])

  const show: ShowToast = (message, options) => {
    setToast({ id: Date.now(), message, ...options })
  }

  return (
    <ToastContext value={show}>
      {children}
      <div
        role="status"
        aria-live="polite"
        className="pointer-events-none fixed right-5 bottom-14 z-[60] flex max-w-[calc(100vw-40px)] justify-end"
      >
        {toast ? (
          <div
            key={toast.id}
            className="pointer-events-auto flex max-w-[520px] items-center gap-3.5 rounded-[14px] bg-toast py-3 pr-3 pl-[18px] text-sm leading-snug text-on-toast shadow-pop"
          >
            <span>{toast.message}</span>
            {toast.onUndo ? (
              <Button
                size="sm"
                variant="ghost"
                className="h-8 shrink-0 border-current text-inherit hover:bg-transparent hover:opacity-80"
                onClick={() => {
                  toast.onUndo?.()
                  setToast(null)
                }}
              >
                Undo
              </Button>
            ) : null}
          </div>
        ) : null}
      </div>
    </ToastContext>
  )
}

/** Shows a short message at the bottom right. Pass `onUndo` to offer an Undo. */
export function useToast(): ShowToast {
  const show = useContext(ToastContext)
  if (!show) throw new Error('useToast needs a ToastProvider above it.')
  return show
}
