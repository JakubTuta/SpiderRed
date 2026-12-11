// Installs the real installer on this PC, checks that the service works, and removes it again.
//
//   bun run smoke:install                       # uses target/release/bundle/nsis
//   bun run smoke:install --installer <path>
//   bun run smoke:install --dir D:\SpiderRedSmoke    # the install folder to try (see below)
//
// It proves what the unit tests cannot (docs/ROADMAP.md, M2; ADR-037): that the per-machine
// installer puts the service in place and starts it, even in a folder the person chose; that the
// install folder is closed, so that no other account can replace the program that runs as the
// system; that all data lives in the `data` folder inside it; that the data of an earlier version
// is moved in; and that an update, a move to another folder and the two kinds of uninstall treat
// the data as asked. It also checks that the app's backend answers with the token from
// endpoint.json.
//
// The install folder is on the D: drive when there is one (a drive where every signed-in user may
// make folders, which is where a folder chosen by hand goes wrong), else on the system drive.
// "Standard user" checks run a command with a basic-user token (`runas /trustlevel`), which turns
// the administrator rights of this shell off.
//
// It CHANGES THIS PC: it installs SpiderRed and removes it. It therefore needs an elevated shell
// and refuses to run when SpiderRed is already installed, unless you pass --force (it then
// uninstalls that installation first, data included). The release workflow runs it on a clean
// GitHub runner.
import { Database } from 'bun:sqlite'
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dir, '..')
const SERVICE = 'SpiderRed'
const legacyDir = join(process.env.ProgramData ?? 'C:\\ProgramData', 'SpiderRed')
const driveRoot = existsSync('D:\\') ? 'D:\\' : `${process.env.SystemDrive ?? 'C:'}\\`
const installDir = option('--dir') ?? join(driveRoot, 'SpiderRedSmoke')
if (!/smoke/i.test(installDir)) {
  // The run deletes these folders (and two next to them) at the start and at the end.
  console.error('The name of --dir must contain "smoke": this script deletes that folder.')
  process.exit(2)
}
const otherDir = `${installDir}-b`
const busyDir = `${installDir}-busy`
const scratch = join(tmpdir(), 'spiderred-smoke')
const WAIT_FOR_SERVICE_MS = 90_000
/** What the installer makes of the install folder: owner, then the permission list. */
const CLOSED_FOLDER = 'D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)'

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

/** The program file the service is registered to run, or `undefined` when there is no service. */
function serviceProgram(): string | undefined {
  const result = Bun.spawnSync(['sc', 'qc', SERVICE], { stdout: 'pipe', stderr: 'ignore' })
  if (result.exitCode !== 0) return undefined
  return /BINARY_PATH_NAME\s*:\s*(.+?)\s+service\s*$/m.exec(result.stdout.toString())?.[1]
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

/**
 * The environment without `PSModulePath`. Windows PowerShell started from PowerShell 7 (the shell of
 * the CI steps) inherits the module path of PowerShell 7, finds its copy of
 * `Microsoft.PowerShell.Security` first and cannot load it, so `Get-Acl` fails. Without the
 * variable it uses its own.
 */
function environmentForWindowsPowerShell(): Record<string, string> {
  const env: Record<string, string> = {}
  for (const [name, value] of Object.entries(process.env)) {
    if (value !== undefined && name.toUpperCase() !== 'PSMODULEPATH') env[name] = value
  }
  return env
}

/**
 * The owner and permissions of `path` as SDDL text, which does not depend on the Windows language.
 * Records a failure when PowerShell gives nothing: an empty text would let every "is not open to"
 * check pass. It does not throw, so the run still reaches the uninstall.
 */
function sddl(path: string): string {
  const result = Bun.spawnSync(
    ['powershell', '-NoProfile', '-Command', `(Get-Acl -LiteralPath '${path}').Sddl`],
    { stdout: 'pipe', stderr: 'pipe', env: environmentForWindowsPowerShell() },
  )
  const text = result.stdout.toString().trim()
  if (text === '') {
    check(false, '', `could not read the permissions of ${path}: ${result.stderr.toString().trim()}`)
  }
  return text
}

/** The permission list part of `sddl`, from `D:` on. */
function dacl(path: string): string {
  const text = sddl(path)
  return text.slice(text.indexOf('D:'))
}

function owner(path: string): string {
  return /^O:([^G]+)G:/.exec(sddl(path))?.[1] ?? ''
}

/**
 * Runs `code` (PowerShell) with a basic-user token: the same account without the administrator
 * rights of this shell. Gives `true` when it ran without an error, `false` when it failed, and
 * `undefined` when it could not be run at all. PowerShell and not `cmd`, because `cmd` lists the
 * folder before it reads a file, which a user without the right to list it may not do, and
 * `del` reports no failure.
 */
let runs = 0
async function asStandardUser(code: string): Promise<boolean | undefined> {
  mkdirSync(scratch, { recursive: true })
  const marker = join(scratch, `run-${runs}.txt`)
  const script = join(scratch, `run-${runs++}.ps1`)
  rmSync(marker, { force: true })
  writeFileSync(
    script,
    `$ErrorActionPreference = 'Stop'\ntry { ${code}; 'ok' | Set-Content -LiteralPath ${quote(marker)} } catch { 'fail' | Set-Content -LiteralPath ${quote(marker)} }\n`,
  )
  Bun.spawnSync(['runas', '/trustlevel:0x20000', `powershell.exe -NoProfile -ExecutionPolicy Bypass -File ${script}`], {
    stdout: 'ignore',
    stderr: 'ignore',
  })
  const deadline = Date.now() + 30_000
  while (Date.now() < deadline) {
    if (existsSync(marker)) {
      await sleep(200)
      return readFileSync(marker, 'utf8').includes('ok')
    }
    await sleep(250)
  }
  return undefined
}

/** A path as a PowerShell string that takes nothing in it as code. */
function quote(path: string): string {
  return `'${path.replaceAll("'", "''")}'`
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
const installer = findInstaller()
console.log(`Installer: ${installer}`)
console.log(`Install folder: ${installDir}`)

/** Runs the installer quietly into `dir`. `/D=` has to be the last argument and has no quotes. */
function install(dir: string): number {
  return Bun.spawnSync([installer, '/S', `/D=${dir}`], { stdout: 'inherit', stderr: 'inherit' }).exitCode
}

/** Runs the uninstaller of the install in `dir` and waits for the service to be gone. */
async function uninstall(dir: string, withData: boolean): Promise<boolean> {
  const uninstaller = join(dir, 'uninstall.exe')
  if (!existsSync(uninstaller)) return false
  // NSIS starts the real uninstaller from a copy and returns at once, so wait for the service.
  Bun.spawnSync([uninstaller, '/S', ...(withData ? ['/DELETEAPPDATA'] : [])], {
    stdout: 'inherit',
    stderr: 'inherit',
  })
  return waitForService(undefined)
}

/** Removes what an install leaves, so a run starts from nothing. */
function wipe(): void {
  for (const dir of [installDir, otherDir, busyDir, legacyDir, scratch]) {
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
  }
}

if (serviceState() !== undefined) {
  if (!process.argv.includes('--force')) {
    console.error('SpiderRed is already installed on this PC. Pass --force to remove it first, data included.')
    process.exit(2)
  }
  step('Removing the SpiderRed that is installed (--force)')
  const program = serviceProgram()
  const folder = program === undefined ? undefined : resolve(program, '..')
  if (folder !== undefined && (await uninstall(folder, true))) console.log('  removed')
  else console.log('  the uninstaller was not found; the folder is deleted by hand')
  if (folder !== undefined) rmSync(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
}
wipe()

/** Everything that must hold after an install into `dir`. */
async function checkInstalled(dir: string, label: string): Promise<void> {
  const data = join(dir, 'data')
  step(`${label}: the program files`)
  const serviceExe = join(dir, 'spiderred-service.exe')
  check(existsSync(serviceExe), 'spiderred-service.exe is installed', `${serviceExe} is missing`)
  if (existsSync(serviceExe)) {
    check(
      !needsVcRuntime(serviceExe),
      'the service does not need the Visual C++ runtime DLL',
      'the service imports VCRUNTIME140.dll, so a PC without it cannot start the service',
    )
  }
  const appExe = join(dir, 'spiderred-desktop.exe')
  check(existsSync(appExe), 'the app is installed', `${appExe} is missing`)
  if (existsSync(appExe)) {
    check(!needsVcRuntime(appExe), 'the app does not need the Visual C++ runtime DLL', 'the app imports VCRUNTIME140.dll')
  }
  check(
    serviceProgram()?.toLowerCase() === serviceExe.toLowerCase(),
    'the service is registered to run from this folder',
    `the service runs ${serviceProgram() ?? 'nothing'}, not ${serviceExe}`,
  )

  step(`${label}: waiting for the service to run`)
  const running = await waitForService('RUNNING')
  check(running, 'the SpiderRed service is running', `the service is ${serviceState() ?? 'missing'}, not RUNNING`)

  step(`${label}: asking the service`)
  const endpointPath = join(data, 'endpoint.json')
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

  step(`${label}: who may use the install folder`)
  console.log(`  ${sddl(dir)}`)
  check(owner(dir) === 'BA', 'the administrators own the install folder', `the owner is ${owner(dir)}, not BA`)
  check(
    dacl(dir) === CLOSED_FOLDER,
    'only the system and administrators may change it, users may read and run',
    `the install folder permissions are ${dacl(dir)}, not ${CLOSED_FOLDER}`,
  )
  check(owner(serviceExe) === 'BA', 'the administrators own the service program', `the owner of the service program is ${owner(serviceExe)}`)
  check(
    !/;;;(WD|AU|IU)\)/.test(dacl(serviceExe)),
    'the service program is not open to everyone or signed-in users',
    `the service program permissions are ${dacl(serviceExe)}`,
  )

  step(`${label}: who may use the data folder`)
  if (existsSync(data)) {
    const acl = sddl(data)
    console.log(`  ${acl}`)
    check(acl.includes(';;;SY)') && acl.includes(';;;BA)'), 'the system and administrators have access', 'the system or administrators lack access')
    check(
      !/;;;(BU|WD|AU|IU)\)/.test(acl),
      'ordinary users have no access to the folder',
      'the data folder is open to users, Everyone or authenticated users',
    )
    check(acl.includes('D:P'), 'the folder does not inherit permissions', 'the folder inherits permissions')
    const endpointAcl = sddl(endpointPath)
    check(endpointAcl.includes(';;;IU)'), 'endpoint.json is readable by signed-in users', `endpoint.json permissions are ${endpointAcl}`)
  } else {
    check(false, '', `${data} does not exist`)
  }

  step(`${label}: what a standard user can do`)
  const control = await asStandardUser(`Set-Content -LiteralPath ${quote(join(scratch, 'control.txt'))} -Value x`)
  if (control !== true) {
    console.log('  skipped: a command could not be run with a basic-user token on this PC')
    return
  }
  const attempt = async (command: string, expected: boolean, good: string, bad: string): Promise<void> => {
    const result = await asStandardUser(command)
    check(result === expected, good, bad)
  }
  await attempt(`Set-Content -LiteralPath ${quote(join(dir, 'planted.txt'))} -Value x`, false, 'cannot add a file to the install folder', 'a standard user added a file to the install folder')
  check(!existsSync(join(dir, 'planted.txt')), 'no planted file is there', 'a planted file is in the install folder')
  await attempt(`Add-Content -LiteralPath ${quote(serviceExe)} -Value x`, false, 'cannot change the service program', 'a standard user changed the service program')
  await attempt(`Remove-Item -LiteralPath ${quote(serviceExe)} -Force`, false, 'cannot delete the service program', 'a standard user deleted the service program')
  await attempt(`[IO.File]::OpenRead(${quote(serviceExe)}).Close()`, true, 'can still read the service program', 'a standard user cannot read the service program')
  await attempt(`Get-ChildItem -LiteralPath ${quote(data)} | Out-Null`, false, 'cannot list the data folder', 'a standard user listed the data folder')
  await attempt(`[IO.File]::OpenRead(${quote(join(data, 'spiderred.db'))}).Close()`, false, 'cannot read the database', 'a standard user read the database')
  await attempt(`[IO.File]::OpenRead(${quote(endpointPath)}).Close()`, true, 'can read endpoint.json (the app needs it)', 'a standard user cannot read endpoint.json')
}

// 1. Data of an earlier version, in the place that version used.
/** Whether the database in `dir`\data is the one the earlier version left (it has the marker). */
function holdsOldDatabase(dir: string): boolean {
  try {
    const database = new Database(join(dir, 'data', 'spiderred.db'), { readonly: true })
    const notes = database.query('SELECT note FROM smoke_marker').all() as { note: string }[]
    database.close()
    return notes[0]?.note === 'from an earlier version'
  } catch {
    return false
  }
}

step('Making the data an earlier version left in ProgramData')
mkdirSync(legacyDir, { recursive: true })
{
  const database = new Database(join(legacyDir, 'spiderred.db'), { create: true })
  database.run('CREATE TABLE smoke_marker (note TEXT)')
  database.run("INSERT INTO smoke_marker VALUES ('from an earlier version')")
  database.close()
}

step('Installing quietly into a folder of its own')
check(install(installDir) === 0, 'the installer finished', 'the installer did not finish')
await checkInstalled(installDir, 'fresh install')

step('The data of the earlier version moved in')
check(!existsSync(legacyDir), 'the old ProgramData folder is gone', `${legacyDir} is still there`)
check(holdsOldDatabase(installDir), 'the database that arrived is the old one', 'the old database did not arrive')

// 2. An update over itself keeps the data.
step('Updating over the same folder')
writeFileSync(join(installDir, 'data', 'keep-me.txt'), 'kept')
check(install(installDir) === 0, 'the installer finished', 'the installer did not finish')
check(existsSync(join(installDir, 'data', 'keep-me.txt')), 'the data is still there', 'the update lost the data')
await checkInstalled(installDir, 'after the update')

// 3. A new folder takes the data of the old one.
step('Installing into another folder')
rmSync(join(installDir, 'data', 'keep-me.txt'), { force: true })
check(install(otherDir) === 0, 'the installer finished', 'the installer did not finish')
check(holdsOldDatabase(otherDir), 'the database moved to the new folder', 'the database did not move to the new folder')
check(!existsSync(join(installDir, 'data')), 'the old data folder is gone', 'the old data folder is still there')
check(!existsSync(installDir), 'the old install folder is gone', 'the old install folder is still there')
await checkInstalled(otherDir, 'in the other folder')

// 4. A folder that holds other files is not taken over.
step('Refusing a folder that holds other files')
mkdirSync(busyDir, { recursive: true })
writeFileSync(join(busyDir, 'mine.txt'), 'not SpiderRed')
const before = sddl(busyDir)
const refused = install(busyDir)
check(refused !== 0, 'the installer says no', 'the installer went on in a folder with other files')
check(sddl(busyDir) === before, 'the folder was left as it was', 'the permissions of the other folder changed')
check(existsSync(join(busyDir, 'mine.txt')), 'its file is still there', 'a file of the other folder is gone')
check(!existsSync(join(busyDir, 'spiderred-service.exe')), 'nothing was installed into it', 'something was installed into it')
check(serviceProgram()?.toLowerCase().startsWith(otherDir.toLowerCase()) ?? false, 'the service still runs from the folder it had', 'the service moved')

// 5. Uninstall that keeps the data, install again, uninstall that deletes it.
step('Uninstalling quietly, keeping the data')
writeFileSync(join(otherDir, 'data', 'keep-me.txt'), 'kept')
check(await uninstall(otherDir, false), 'the service is removed', `the service is still there (${serviceState() ?? 'unknown'})`)
check(existsSync(join(otherDir, 'data', 'keep-me.txt')), 'the data is kept', 'the uninstaller deleted the data')
check(!existsSync(join(otherDir, 'spiderred-service.exe')), 'the program is removed', 'the program is still there')

step('Installing again over the kept data')
check(install(otherDir) === 0, 'the installer finished', 'the installer did not finish')
check(existsSync(join(otherDir, 'data', 'keep-me.txt')), 'the kept data is there again', 'the kept data was lost')
await checkInstalled(otherDir, 'on the second install')

step('Uninstalling quietly, deleting the data')
check(await uninstall(otherDir, true), 'the service is removed', `the service is still there (${serviceState() ?? 'unknown'})`)
check(!existsSync(join(otherDir, 'data')), 'the data is deleted', 'the data is still there')
check(!existsSync(otherDir), 'the install folder is gone', 'the install folder is still there')

wipe()
if (problems.length > 0) {
  console.error(`\n${problems.length} check(s) failed:\n  - ${problems.join('\n  - ')}`)
  process.exit(1)
}
console.log('\nThe installer works: installed into a folder of the person\'s choice, closed to other accounts, data kept and moved as asked, then removed.')
