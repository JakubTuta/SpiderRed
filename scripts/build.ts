// Builds the installer: `bun run build`.
//
// Without any setting this makes the same unsigned installer as before. Two optional settings
// (environment variables) turn on what a release needs (ADR-028, docs/DEVELOPMENT.md):
//
//   SPIDERRED_SIGN_COMMAND          A command that code-signs one file, with `%1` where the path of
//                                   the file goes, for example
//                                   signtool sign /fd sha256 /tr <timestamp url> /td sha256 /sha1 <thumbprint> %1
//                                   Used for spiderred-service.exe, the app and the installer.
//   TAURI_SIGNING_PRIVATE_KEY       The private key of the updater (or its path), and
//   TAURI_SIGNING_PRIVATE_KEY_PASSWORD  its password. Makes the build write the signature file
//                                   (`.sig`) that the app checks before it starts an update.
//
// Empty values count as not set, so a CI job can pass secrets that do not exist yet.
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dir, '..')
const serviceExe = join(root, 'target', 'release', 'spiderred-service.exe')
const bundleDir = join(root, 'target', 'release', 'bundle', 'nsis')
const overlayPath = join(root, 'target', 'build-overlay.json')
const PLACEHOLDER_KEY_PREFIX = 'REPLACE_'

const signCommand = process.env.SPIDERRED_SIGN_COMMAND?.trim() || undefined
const updaterKey =
  process.env.TAURI_SIGNING_PRIVATE_KEY?.trim() ||
  process.env.TAURI_SIGNING_PRIVATE_KEY_PATH?.trim() ||
  undefined

function fail(message: string): never {
  console.error(message)
  process.exit(1)
}

function run(command: string[], what: string): void {
  const result = Bun.spawnSync(command, { cwd: root, stdout: 'inherit', stderr: 'inherit' })
  if (result.exitCode !== 0) fail(`${what} failed (exit code ${result.exitCode}).`)
}

/** Signs one file with the command from `SPIDERRED_SIGN_COMMAND`. */
async function sign(file: string): Promise<void> {
  if (signCommand === undefined) return
  const command = signCommand.replaceAll('%1', `"${file}"`)
  console.log(`Signing ${file}`)
  const result = await Bun.$`${{ raw: command }}`.cwd(root).nothrow()
  if (result.exitCode !== 0) fail(`Signing ${file} failed (exit code ${result.exitCode}).`)
}

if (updaterKey !== undefined) {
  const config = JSON.parse(readFileSync(join(root, 'apps', 'desktop', 'tauri.conf.json'), 'utf8')) as {
    plugins?: { updater?: { pubkey?: string } }
  }
  const pubkey = config.plugins?.updater?.pubkey ?? ''
  if (pubkey === '' || pubkey.startsWith(PLACEHOLDER_KEY_PREFIX)) {
    fail(
      'apps/desktop/tauri.conf.json still has the placeholder updater public key. ' +
        'Put the public key that belongs to TAURI_SIGNING_PRIVATE_KEY into plugins.updater.pubkey ' +
        'first, or an installed app could never verify the update (docs/DEVELOPMENT.md, "Releasing").',
    )
  }
}

console.log('Building spiderred-service (release)...')
run(['cargo', 'build', '--release', '--locked', '-p', 'spiderred-service'], 'Building the service')
await sign(serviceExe)

// What this run adds to apps/desktop/tauri.conf.json. Written to a file, so it never ends up in
// a commit and the secrets stay in the environment.
const overlay: { bundle: { createUpdaterArtifacts?: boolean; windows?: { signCommand?: string } } } =
  { bundle: {} }
if (updaterKey !== undefined) overlay.bundle.createUpdaterArtifacts = true
if (signCommand !== undefined) overlay.bundle.windows = { signCommand }
mkdirSync(join(root, 'target'), { recursive: true })
writeFileSync(overlayPath, JSON.stringify(overlay, null, 2))

console.log(
  `Bundling the installer (code signing: ${signCommand === undefined ? 'off' : 'on'}, update files: ${updaterKey === undefined ? 'off' : 'on'})...`,
)
run(
  [
    'bun',
    'run',
    'tauri',
    'build',
    '--config',
    'apps/desktop/tauri.bundle.conf.json',
    '--config',
    overlayPath,
  ],
  'Building the installer',
)

console.log('\nBuilt:')
for (const name of readdirSync(bundleDir)) {
  const { size } = statSync(join(bundleDir, name))
  console.log(`  ${join('target', 'release', 'bundle', 'nsis', name)}  (${(size / 1_048_576).toFixed(1)} MB)`)
}
if (signCommand === undefined) {
  console.log('\nThe installer is NOT code-signed: Windows SmartScreen will warn when it is run.')
}
if (updaterKey === undefined) {
  console.log('No update files were made (no TAURI_SIGNING_PRIVATE_KEY): this build cannot be offered as an update.')
}
