import { savedTheme, type ThemeChoice } from '@/lib/screen-flags'

const QUERY = '(prefers-color-scheme: dark)'

/** Whether the page should be dark for this choice. "system" asks Windows. */
export function isDark(choice: ThemeChoice): boolean {
  if (choice === 'system') return window.matchMedia(QUERY).matches
  return choice === 'dark'
}

/** Puts the chosen theme on the page. Call it again whenever the choice changes. */
export function applyTheme(choice: ThemeChoice): void {
  document.documentElement.classList.toggle('dark', isDark(choice))
}

/** Applies the saved theme and keeps following Windows while the choice is "system". */
export function startTheme(): void {
  applyTheme(savedTheme())
  window.matchMedia(QUERY).addEventListener('change', () => {
    if (savedTheme() === 'system') applyTheme('system')
  })
}
