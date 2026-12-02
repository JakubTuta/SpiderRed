// Refreshes the bundled list of hardware-address makers (IEEE OUI, MA-L) used to say
// "Made by Samsung". Run it by hand: `bun run data:oui`. Never runs in the app or in CI.
//
// It downloads the public IEEE registry and writes crates/core/data/oui.tsv, one line per
// maker: the first six hex digits of the address, a tab, and the registered name. See ADR-018.
import { writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const SOURCE = 'https://standards-oui.ieee.org/oui/oui.csv'
const root = resolve(import.meta.dir, '..')
const target = join(root, 'crates', 'core', 'data', 'oui.tsv')

/** Splits CSV text into rows. Handles quoted fields with commas, quotes ("") and line breaks. */
function parseCsv(text: string): string[][] {
  const rows: string[][] = []
  let row: string[] = []
  let field = ''
  let quoted = false
  for (let i = 0; i < text.length; i++) {
    const c = text.charAt(i)
    if (quoted) {
      if (c === '"' && text.charAt(i + 1) === '"') {
        field += '"'
        i++
      } else if (c === '"') {
        quoted = false
      } else {
        field += c
      }
    } else if (c === '"') {
      quoted = true
    } else if (c === ',') {
      row.push(field)
      field = ''
    } else if (c === '\n' || c === '\r') {
      if (c === '\r' && text.charAt(i + 1) === '\n') i++
      row.push(field)
      field = ''
      if (row.length > 1 || row[0] !== '') rows.push(row)
      row = []
    } else {
      field += c
    }
  }
  if (field !== '' || row.length > 0) {
    row.push(field)
    rows.push(row)
  }
  return rows
}

const response = await fetch(SOURCE, { headers: { 'User-Agent': 'SpiderRed-data-update' } })
if (!response.ok) {
  console.error(`Download failed: HTTP ${response.status}`)
  process.exit(1)
}
const rows = parseCsv(await response.text())
const header = rows.shift()
if (header?.[0] !== 'Registry' || header[1] !== 'Assignment' || header[2] !== 'Organization Name') {
  console.error('The IEEE file has a different layout than expected. Check the script.')
  process.exit(1)
}

const makers = new Map<string, string>()
for (const [registry, assignment, rawName] of rows) {
  if (registry !== 'MA-L' || !assignment || !/^[0-9A-F]{6}$/i.test(assignment) || !rawName) continue
  const name = rawName.replace(/\s+/g, ' ').trim()
  // IEEE hides some makers behind "Private". That says nothing, so it is left out.
  if (name === '' || name.toLowerCase() === 'private') continue
  makers.set(assignment.toUpperCase(), name)
}
if (makers.size < 10_000) {
  console.error(`Only ${makers.size} makers found. Refusing to overwrite the list.`)
  process.exit(1)
}

const lines = [...makers.entries()]
  .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
  .map(([prefix, name]) => `${prefix}\t${name}`)
const text = [
  `# IEEE MA-L assignments, from ${SOURCE}`,
  `# Downloaded ${new Date().toISOString().slice(0, 10)} by scripts/update-oui.ts. Do not edit by hand.`,
  '# The IEEE Registration Authority publishes this list for anyone to use (see ADR-018).',
  '# Format: six hex digits, a tab, the registered name. Sorted by the hex digits.',
  ...lines,
  '',
].join('\n')
writeFileSync(target, text, 'utf8')
console.log(`Wrote ${makers.size} makers to ${target}`)
