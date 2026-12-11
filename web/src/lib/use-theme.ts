import { useSyncExternalStore } from 'react'

import { rememberTheme, savedTheme, type ThemeChoice } from '@/lib/screen-flags'
import { applyTheme, isDark } from '@/lib/theme'

const listeners = new Set<() => void>()

function notify() {
  listeners.forEach((listener) => {
    listener()
  })
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  // Windows can change its own theme while the choice is "system".
  const query = window.matchMedia('(prefers-color-scheme: dark)')
  query.addEventListener('change', listener)
  return () => {
    listeners.delete(listener)
    query.removeEventListener('change', listener)
  }
}

/** Saves a theme choice and puts it on the page. */
export function chooseTheme(choice: ThemeChoice): void {
  rememberTheme(choice)
  applyTheme(choice)
  notify()
}

/** The chosen theme, whether the page is dark now, and a way to change it. */
export function useTheme(): {
  choice: ThemeChoice
  dark: boolean
  choose: (choice: ThemeChoice) => void
} {
  const choice = useSyncExternalStore(subscribe, savedTheme)
  const dark = useSyncExternalStore(subscribe, () => isDark(savedTheme()))
  return { choice, dark, choose: chooseTheme }
}
