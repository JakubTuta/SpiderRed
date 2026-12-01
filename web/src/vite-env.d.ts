/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Overrides where the API lives. Unset in normal use. */
  readonly VITE_API_BASE_URL?: string
}

interface ImportMeta {
  readonly env: ImportMetaEnv
}
