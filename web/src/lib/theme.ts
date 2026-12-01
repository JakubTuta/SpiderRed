/** Applies the system light/dark preference to the page and keeps following it. */
export function followSystemTheme(): void {
  const query = window.matchMedia('(prefers-color-scheme: dark)')
  const apply = () => {
    document.documentElement.classList.toggle('dark', query.matches)
  }
  apply()
  query.addEventListener('change', apply)
}
