// Installs the real installer on this PC, checks that the service works, and removes it again.
//
//   bun run smoke:install                       # uses target/release/bundle/nsis
//   bun run smoke:install --installer <path>
//
// It proves what the unit tests cannot (docs/ROADMAP.md, M2): that the per-machine installer
// puts the service in place and starts it, that the app's backend answers with the token from
// endpoint.json, that the data folder is closed to ordinary users, and that uninstalling takes
// the service away.
//
// It CHANGES THIS PC: it installs SpiderRed and removes it. It therefore needs an elevated shell
// and refuses to run when SpiderRed is already installed, unless you pass --force (it then
// replaces that installation and removes it at the end, data included). The release workflow
// runs it on a clean GitHub runner.
import { existsSync, readFileSync, readdirSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dir, '..')
const SERVICE = 'SpiderRed'
const installDir = join(process.env.ProgramFiles ?? 'C:\\Program Files', 'SpiderRed')
const dataDir = join(process.env.ProgramData ?? 'C:\\ProgramData', 'SpiderRed')
const WAIT_FOR_SERVICE_MS = 90_000

const problems: string[] = []

function option(name: string): string | undefined {
  const index = process.argv.indexOf(name)
  return index === -1 ? undefined : process.argv[index + 1]
}

function step(message: string): void {
  console.log(`\n== ${message}`)
}

function check(ok: boolean, good: string, bad: string): void {
  if (ok) console.log(`  ok: ${good}`)
  else {
    console.error(`  FAILED: ${bad}`)
    problems.push(bad)
  }
}

function sleep(ms: number): Promise<void> {
  return new Promise((done) => setTimeout(done, ms))
}

function elevated(): boolean {
  // `net session` only works with administrator rights.
  return Bun.spawnSync(['net', 'session'], { stdout: 'ignore', stderr: 'ignore' }).exitCode === 0
}

/** The state word of `sc query` ("RUNNING", "STOPPED"), or `undefined` when there is no service. */
function serviceState(): string | undefined {
  const result = Bun.spawnSync(['sc', 'query', SERVICE], { stdout: 'pipe', stderr: 'ignore' })
  if (result.exitCode !== 0) return undefined
  return /STATE\s*:\s*\d+\s+(\w+)/.exec(result.stdout.toString())?.[1]
}

async function waitForService(state: string | undefined): Promise<boolean> {
  const deadline = Date.now() + WAIT_FOR_SERVICE_MS
  while (Date.now() < deadline) {
    if (serviceState() === state) return true
    await sleep(1000)
  }
  return serviceState() === state
}

/** Whether a program file asks Windows for the Visual C++ runtime DLL. */
function needsVcRuntime(path: string): boolean {
  return /VCRUNTIME140/i.test(readFileSync(path).toString('latin1'))
}

function sddl(path: string): string {
  const result = Bun.spawnSync(
    ['powershell', '-NoProfile', '-Command', `(Get-Acl -LiteralPath '${path}').Sddl`],
    { stdout: 'pipe', stderr: 'pipe' },
  )
  return result.stdout.toString().trim()
}

function findInstaller(): string {
  const given = option('--installer')
  if (given !== undefined) return resolve(given)
  const dir = join(root, 'target', 'release', 'bundle', 'nsis')
  const found = existsSync(dir) ? readdirSync(dir).find((name) => name.endsWith('-setup.exe')) : undefined
  if (found === undefined) {
    console.error('No installer found. Run `bun run build` first, or pass --installer <path>.')
    process.exit(2)
  }
  return join(dir, found)
}

if (!elevated()) {
  console.error('Run this from an elevated (administrator) shell: it installs a Windows service.')
  process.exit(2)
}
const force = process.argv.includes('--force')
if (serviceState() !== undefined && !force) {
  console.error('SpiderRed is already installed on this PC. Pass --force to replace and remove it.')
  process.exit(2)
}
const installer = findInstaller()
console.log(`Installer: ${installer}`)

step('Installing quietly')
const install = Bun.spawnSync([installer, '/S'], { stdout: 'inherit', stderr: 'inherit' })
check(install.exitCode === 0, 'the installer finished', `the installer exited with ${install.exitCode}`)

step('Checking the program files')
const serviceExe = join(installDir, 'spiderred-service.exe')
check(existsSync(serviceExe), 'spiderred-service.exe is installed', `${serviceExe} is missing`)
if (existsSync(serviceExe)) {
  check(
    !needsVcRuntime(serviceExe),
    'the service does not need the Visual C++ runtime DLL',
    'the service imports VCRUNTIME140.dll, so a PC without it cannot start the service',
  )
}
const appExe = join(installDir, 'spiderred-desktop.exe')
check(existsSync(appExe), 'the app is installed', `${appExe} is missing`)
if (existsSync(appExe)) {
  check(!needsVcRuntime(appExe), 'the app does not need the Visual C++ runtime DLL', 'the app imports VCRUNTIME140.dll')
}

step('Waiting for the service to run')
const running = await waitForService('RUNNING')
check(running, 'the SpiderRed service is running', `the service is ${serviceState() ?? 'missing'}, not RUNNING`)

step('Asking the service')
const endpointPath = join(dataDir, 'endpoint.json')
let healthy = false
if (running && existsSync(endpointPath)) {
  const endpoint = JSON.parse(readFileSync(endpointPath, 'utf8')) as { port: number; token: string }
  try {
    const response = await fetch(`http://127.0.0.1:${endpoint.port}/api/v1/health`, {
      headers: { Authorization: `Bearer ${endpoint.token}` },
    })
    const health = (await response.json()) as { status?: string; mode?: string; version?: string }
    console.log(`  the service says: ${JSON.stringify(health)}`)
    healthy = response.status === 200 && health.mode === 'service'
    const wrong = await fetch(`http://127.0.0.1:${endpoint.port}/api/v1/health`)
    check(wrong.status === 401, 'a request without the token is turned away', `no token gave ${wrong.status}, not 401`)
  } catch (error) {
    console.error(`  could not ask the service: ${String(error)}`)
  }
}
check(healthy, '/api/v1/health answers with mode "service"', 'the service did not answer /api/v1/health as the service')

step('Checking who may use the data folder')
if (existsSync(dataDir)) {
  const acl = sddl(dataDir)
  console.log(`  ${acl}`)
  check(acl.includes(';;;SY)') && acl.includes(';;;BA)'), 'the system and administrators have access', 'the system or administrators lack access')
  check(
    !/;;;(BU|WD|AU|IU)\)/.test(acl),
    'ordinary users have no access to the folder',
    'the data folder is open to users, Everyone or authenticated users',
  )
  // The text is owner, group, then the DACL ("O:BAG:SYD:P(...)"). `D:P` marks a protected DACL.
  check(acl.includes('D:P'), 'the folder does not inherit permissions', 'the folder inherits permissions')
} else {
  check(false, '', `${dataDir} does not exist`)
}

step('Uninstalling quietly')
const uninstaller = join(installDir, 'uninstall.exe')
if (existsSync(uninstaller)) {
  const uninstall = Bun.spawnSync([uninstaller, '/S'], { stdout: 'inherit', stderr: 'inherit' })
  check(uninstall.exitCode === 0, 'the uninstaller finished', `the uninstaller exited with ${uninstall.exitCode}`)
  // NSIS starts the real uninstaller from a copy and returns at once. Wait for the service.
  const gone = await waitForService(undefined)
  check(gone, 'the service is removed', `the service is still there (${serviceState() ?? 'unknown'})`)
} else {
  check(false, '', `${uninstaller} is missing`)
}
rmSync(dataDir, { recursive: true, force: true })

if (problems.length > 0) {
  console.error(`\n${problems.length} check(s) failed:\n  - ${problems.join('\n  - ')}`)
  process.exit(1)
}
console.log('\nThe installer works: service installed, running and answering, then removed.')
