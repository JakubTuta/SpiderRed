// Fails if the generated TypeScript API types are out of date with the Rust definitions.
//
// It regenerates the types into a scratch folder and compares them with the committed ones in
// web/src/api/generated. To fix a failure, run `bun run gen:types` and commit the result.
import { mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dir, '..')
const committed = join(root, 'web', 'src', 'api', 'generated')
const scratch = join(root, 'target', 'ts-check')

rmSync(scratch, { recursive: true, force: true })
mkdirSync(scratch, { recursive: true })

const run = Bun.spawnSync(
  ['cargo', 'test', '-p', 'spiderred-core', '--locked', 'export_bindings'],
  { cwd: root, env: { ...process.env, TS_RS_EXPORT_DIR: scratch }, stdout: 'ignore', stderr: 'inherit' },
)
if (run.exitCode !== 0) {
  console.error('Generating the API types failed.')
  process.exit(1)
}

const read = (dir: string): Map<string, string> =>
  new Map(
    readdirSync(dir)
      .filter((name) => name.endsWith('.ts'))
      .map((name) => [name, readFileSync(join(dir, name), 'utf8').replaceAll('\r\n', '\n')]),
  )

const expected = read(scratch)
const actual = read(committed)
const problems: string[] = []

for (const [name, text] of expected) {
  if (!actual.has(name)) problems.push(`missing: ${name}`)
  else if (actual.get(name) !== text) problems.push(`out of date: ${name}`)
}
for (const name of actual.keys()) {
  if (!expected.has(name)) problems.push(`no longer generated: ${name}`)
}

if (problems.length > 0) {
  console.error('The generated API types are stale:\n  ' + problems.join('\n  '))
  console.error('Run `bun run gen:types` and commit the changes in web/src/api/generated.')
  process.exit(1)
}
console.log(`API types are up to date (${expected.size} files).`)
