/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Overrides where the API lives. Unset in normal use. */
  readonly VITE_API_BASE_URL?: string
  /** The token to send with `VITE_API_BASE_URL`. Unset in normal use. */
  readonly VITE_API_TOKEN?: string
}

interface ImportMeta {
  readonly env: ImportMetaEnv
}
