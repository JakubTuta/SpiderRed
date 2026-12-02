// Runs the backend for a while and checks its CPU and memory against the budgets of
// milestone M3 (docs/ROADMAP.md): about 2% of a CPU core and 150 MB of memory.
//
//   bun run soak                  # 30 minutes
//   bun run soak --minutes 5      # a shorter run
//
// It builds `spiderred-service` in release mode, runs it in the console with a scratch database
// and its own port, and samples the process every 10 seconds. It also asks the backend, at the
// end, whether it really recorded history during the run. The numbers depend on the PC and on
// whether this shell has administrator rights (per-program traffic needs them), and the script
// says which it was. It exits with 1 when a budget is broken.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const BUDGET_CPU_PERCENT_OF_ONE_CORE = 2
const BUDGET_MEMORY_MB = 150
const SAMPLE_EVERY_MS = 10_000
/** The first minute is start-up work: opening the database, the first search. Reported apart. */
const WARM_UP_MS = 60_000
const PORT = 47_891

const root = resolve(import.meta.dir, '..')

function option(name: string): string | undefined {
  const index = process.argv.indexOf(name)
  return index === -1 ? undefined : process.argv[index + 1]
}

const minutes = Number(option('--minutes') ?? 30)
if (!Number.isFinite(minutes) || minutes < 2) {
  console.error('--minutes must be a number of at least 2.')
  process.exit(2)
}

function isElevated(): boolean {
  // `net session` only works with administrator rights.
  return Bun.spawnSync(['net', 'session'], { stdout: 'ignore', stderr: 'ignore' }).exitCode === 0
}

console.log(`Building spiderred-service (release)...`)
const build = Bun.spawnSync(['cargo', 'build', '--release', '-p', 'spiderred-service', '--locked'], {
  cwd: root,
  stdout: 'inherit',
  stderr: 'inherit',
})
if (build.exitCode !== 0) process.exit(1)

const scratch = mkdtempSync(join(tmpdir(), 'spiderred-soak-'))
const dbPath = join(scratch, 'spiderred.db')
const exe = join(root, 'target', 'release', 'spiderred-service.exe')
const service = Bun.spawn([exe, '--port', String(PORT), '--db', dbPath], {
  cwd: root,
  stdout: 'ignore',
  stderr: 'ignore',
})
const pid = service.pid
const elevated = isElevated()
console.log(
  `Started spiderred-service (pid ${pid}) for ${minutes} minutes. ` +
    `Administrator rights: ${elevated ? 'yes' : 'no (per-program traffic cannot be measured)'}.`,
)

interface Sample {
  atMs: number
  cpuMs: number
  workingSetBytes: number
  privateBytes: number
}

function sample(startedAt: number): Sample | undefined {
  const command =
    `$p = Get-Process -Id ${pid} -ErrorAction Stop; ` +
    `"$([int64]$p.TotalProcessorTime.TotalMilliseconds) $($p.WorkingSet64) $($p.PrivateMemorySize64)"`
  const run = Bun.spawnSync(['powershell', '-NoProfile', '-NonInteractive', '-Command', command], {
    stdout: 'pipe',
    stderr: 'ignore',
  })
  if (run.exitCode !== 0) return undefined
  const [cpuMs, workingSetBytes, privateBytes] = run.stdout.toString().trim().split(' ').map(Number)
  if (cpuMs === undefined || workingSetBytes === undefined || privateBytes === undefined) {
    return undefined
  }
  return { atMs: Date.now() - startedAt, cpuMs, workingSetBytes, privateBytes }
}

const startedAt = Date.now()
const samples: Sample[] = []
let ended = false
void service.exited.then(() => {
  ended = true
})

while (Date.now() - startedAt < minutes * 60_000 && !ended) {
  const taken = sample(startedAt)
  if (taken === undefined) break
  samples.push(taken)
  await Bun.sleep(SAMPLE_EVERY_MS)
}

/** What the backend says it recorded. Read before it is stopped. */
async function recordedWatchSeconds(): Promise<number | undefined> {
  try {
    const endpoint = JSON.parse(readFileSync(join(scratch, 'endpoint.json'), 'utf8')) as {
      port: number
      token: string
    }
    const response = await fetch(`http://127.0.0.1:${endpoint.port}/api/v1/history/usage?range=day`, {
      headers: { Authorization: `Bearer ${endpoint.token}` },
    })
    if (!response.ok) return undefined
    const usage = (await response.json()) as { items: { watchedSeconds: number }[] }
    return usage.items.reduce((sum, bucket) => sum + bucket.watchedSeconds, 0)
  } catch {
    return undefined
  }
}

// Whether it died during the run. Stopping it below sets `ended` too, so remember it now.
const diedEarly = ended
const recorded = diedEarly ? undefined : await recordedWatchSeconds()
if (!diedEarly) service.kill()
await service.exited
// Windows may keep the files open for a moment after the process ends.
await Bun.sleep(500)

const dbBytes = [dbPath, `${dbPath}-wal`]
  .filter((path) => existsSync(path))
  .reduce((sum, path) => sum + statSync(path).size, 0)
rmSync(scratch, { recursive: true, force: true })

if (diedEarly || samples.length < 3) {
  console.error('The backend stopped on its own, or could not be measured. No result.')
  process.exit(1)
}

const first = samples[0]
const last = samples[samples.length - 1]
const steady = samples.filter((entry) => entry.atMs >= WARM_UP_MS)
const steadyFirst = steady[0] ?? first
if (first === undefined || last === undefined || steadyFirst === undefined) process.exit(1)

/** CPU time used between two samples, as a percent of one core. */
const percentOfOneCore = (from: Sample, to: Sample): number =>
  ((to.cpuMs - from.cpuMs) / Math.max(1, to.atMs - from.atMs)) * 100

const cores = navigator.hardwareConcurrency
const steadyCpu = percentOfOneCore(steadyFirst, last)
const wholeRunCpu = percentOfOneCore(first, last)
const peakWorkingSetMb = Math.max(...samples.map((entry) => entry.workingSetBytes)) / 1e6
const peakPrivateMb = Math.max(...samples.map((entry) => entry.privateBytes)) / 1e6

console.log('')
console.log(`Samples: ${samples.length} over ${((last.atMs - first.atMs) / 60_000).toFixed(1)} minutes`)
console.log(
  `CPU after warm-up: ${steadyCpu.toFixed(2)}% of one core (${(steadyCpu / cores).toFixed(2)}% of this PC, ${cores} cores)`,
)
console.log(`CPU over the whole run: ${wholeRunCpu.toFixed(2)}% of one core`)
console.log(`Memory, peak working set: ${peakWorkingSetMb.toFixed(1)} MB (private: ${peakPrivateMb.toFixed(1)} MB)`)
console.log(`Database after the run: ${(dbBytes / 1e6).toFixed(2)} MB`)
console.log(
  recorded === undefined
    ? 'History: could not be read back from the backend.'
    : `History: ${recorded} seconds of watching recorded in the last day.`,
)
console.log(`Administrator rights: ${elevated ? 'yes' : 'no'}`)

const problems: string[] = []
if (steadyCpu > BUDGET_CPU_PERCENT_OF_ONE_CORE) {
  problems.push(`CPU ${steadyCpu.toFixed(2)}% is over the budget of ${BUDGET_CPU_PERCENT_OF_ONE_CORE}% of one core`)
}
if (peakWorkingSetMb > BUDGET_MEMORY_MB) {
  problems.push(`memory ${peakWorkingSetMb.toFixed(1)} MB is over the budget of ${BUDGET_MEMORY_MB} MB`)
}
// A run that records no history proves nothing about the cost of recording it.
const expectedSeconds = (last.atMs / 1000) * 0.8
if (recorded === undefined || recorded < expectedSeconds) {
  problems.push(`history was not recorded as expected (${recorded ?? 'nothing'} seconds, wanted ${Math.round(expectedSeconds)})`)
}

if (problems.length > 0) {
  console.error('\nBudget broken:\n  ' + problems.join('\n  '))
  process.exit(1)
}
console.log('\nWithin budget.')
