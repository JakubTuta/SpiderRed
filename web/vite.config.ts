import babel from '@rolldown/plugin-babel'
import tailwindcss from '@tailwindcss/vite'
import { tanstackRouter } from '@tanstack/router-plugin/vite'
import react, { reactCompilerPreset } from '@vitejs/plugin-react'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vitest/config'

/** Port of `spiderred-service` (`bun run dev:server`). */
const BACKEND = 'http://127.0.0.1:47821'

/**
 * The API token of the running backend (ADR-019). `spiderred-service` writes it to
 * `endpoint.json` and changes it on every start, so it is read again for each request.
 */
function readApiToken(): string | undefined {
  try {
    const file = join(process.env.LOCALAPPDATA ?? '', 'SpiderRed', 'endpoint.json')
    const endpoint = JSON.parse(readFileSync(file, 'utf8')) as { token?: unknown }
    return typeof endpoint.token === 'string' ? endpoint.token : undefined
  } catch {
    return undefined
  }
}

export default defineConfig({
  plugins: [
    // The router plugin must come before the React plugin.
    tanstackRouter({ target: 'react', autoCodeSplitting: true }),
    react(),
    babel({ presets: [reactCompilerPreset()] }),
    tailwindcss(),
  ],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  // Tauri expects a fixed port and must see Rust errors in the terminal.
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      // `changeOrigin` rewrites the Host header to the backend's, which the backend requires.
      // The proxy adds the token, so the page itself never holds it.
      '/api': {
        target: BACKEND,
        changeOrigin: true,
        configure: (proxy) => {
          proxy.on('proxyReq', (proxyReq) => {
            const token = readApiToken()
            if (token !== undefined) proxyReq.setHeader('Authorization', `Bearer ${token}`)
          })
        },
      },
    },
  },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.test.{ts,tsx}'],
    css: false,
    // Every test renders a whole page with MSW. On a busy machine one can pass the defaults (5 s a
    // test, 1 s a query), so both are generous: a test that waits longer is slow, not wrong.
    testTimeout: 15_000,
    env: { VITE_API_BASE_URL: 'http://api.test', VITE_API_TOKEN: 'test-token' },
    // Only for `bun run --cwd web test --coverage`, run by hand. There is no coverage gate.
    coverage: {
      provider: 'v8',
      reporter: ['text'],
      include: ['src/**/*.{ts,tsx}'],
      exclude: [
        'src/api/generated/**',
        'src/components/ui/**',
        'src/routeTree.gen.ts',
        'src/test/**',
        '**/*.test.*',
      ],
    },
  },
})
