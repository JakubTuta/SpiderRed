// Prepares what a GitHub release needs besides the installer (ADR-028).
//
//   bun scripts/release-manifest.ts --check-tag v0.2.0
//       Fails unless the tag matches the version in Cargo.toml and CHANGELOG.md has a section
//       for it. The release workflow runs this first.
//
//   bun scripts/release-manifest.ts
//       Reads the installer and its signature (`.sig`) from target/release/bundle/nsis and writes
//         latest.json   what the app asks for once a day: the newest version, its notes, and where
//                       its installer is. The signature in it is what the app checks.
//         notes.md      the release notes, from the matching CHANGELOG.md section.
//       Both go next to the installer, or into the folder given with --out-dir.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const REPOSITORY = 'JakubTuta/SpiderRed'
/** The app shows the notes as plain text in Settings. Longer text is cut. */
const MAX_NOTES_LENGTH = 2000

const root = resolve(import.meta.dir, '..')

function option(name: string): string | undefined {
  const index = process.argv.indexOf(name)
  return index === -1 ? undefined : process.argv[index + 1]
}

function fail(message: string): never {
  console.error(message)
  process.exit(1)
}

/** The version in `[workspace.package]` of Cargo.toml: the one place the version lives. */
function workspaceVersion(): string {
  const toml = readFileSync(join(root, 'Cargo.toml'), 'utf8')
  const section = /\[workspace\.package\]([\s\S]*?)(\n\[|$)/.exec(toml)?.[1] ?? ''
  const version = /^version\s*=\s*"([^"]+)"/m.exec(section)?.[1]
  if (version === undefined) fail('Could not find the version in [workspace.package] of Cargo.toml.')
  return version
}

/** The lines of the CHANGELOG.md section `## [version]`, or `undefined` when there is none. */
function changelogSection(version: string): string | undefined {
  const text = readFileSync(join(root, 'CHANGELOG.md'), 'utf8').replaceAll('\r\n', '\n')
  const start = text.search(new RegExp(`^## \\[${version.replaceAll('.', '\\.')}\\]`, 'm'))
  if (start === -1) return undefined
  const rest = text.slice(start)
  const lines = rest.split('\n').slice(1)
  const end = lines.findIndex((line) => line.startsWith('## ['))
  return (end === -1 ? lines : lines.slice(0, end)).join('\n').trim()
}

/** Plain text for the app: no bold marks, no code ticks, links reduced to their words. */
function plain(markdown: string): string {
  const text = markdown
    .replaceAll('**', '')
    .replaceAll('`', '')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/^### /gm, '')
    .trim()
  return text.length <= MAX_NOTES_LENGTH ? text : `${text.slice(0, MAX_NOTES_LENGTH - 1).trimEnd()}…`
}

const version = workspaceVersion()

const tag = option('--check-tag')
if (tag !== undefined) {
  if (tag !== `v${version}`) {
    fail(`The tag is ${tag}, but Cargo.toml says version ${version}. Change one of them.`)
  }
  if (changelogSection(version) === undefined) {
    fail(`CHANGELOG.md has no section "## [${version}]". Move the Unreleased notes into it first.`)
  }
  console.log(`The tag ${tag} matches version ${version} and CHANGELOG.md.`)
  process.exit(0)
}

const outDir = resolve(option('--out-dir') ?? join(root, 'target', 'release', 'bundle', 'nsis'))
const installerName = `SpiderRed_${version}_x64-setup.exe`
const installerPath = join(outDir, installerName)
const signaturePath = `${installerPath}.sig`
for (const path of [installerPath, signaturePath]) {
  if (!existsSync(path)) {
    fail(`${path} does not exist. Build with TAURI_SIGNING_PRIVATE_KEY set (bun run build) first.`)
  }
}

const notes = changelogSection(version) ?? ''
const manifest = {
  version,
  notes: plain(notes),
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {
      signature: readFileSync(signaturePath, 'utf8').trim(),
      url: `https://github.com/${REPOSITORY}/releases/download/v${version}/${installerName}`,
    },
  },
}

mkdirSync(outDir, { recursive: true })
writeFileSync(join(outDir, 'latest.json'), `${JSON.stringify(manifest, null, 2)}\n`)
writeFileSync(join(outDir, 'notes.md'), `${notes === '' ? `SpiderRed ${version}` : notes}\n`)
console.log(`Wrote latest.json and notes.md for version ${version} in ${outDir}.`)
