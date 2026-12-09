// Refreshes the bundled public suffix list: the names that are shared by many owners, such as
// `com` or `co.uk`. SpiderRed refuses to block one of them as a website. Run it by hand:
// `bun run data:psl`. Never runs in the app or in CI.
//
// It downloads the list of publicsuffix.org, keeps the ICANN section and writes
// crates/core/data/public_suffixes.txt, one rule a line: `co.uk`, `*.ck` or `!www.ck`.
// The list is published under the Mozilla Public License 2.0. It is data that is read, not
// code that is linked, and the file keeps its notice.
import { writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const SOURCE = 'https://publicsuffix.org/list/public_suffix_list.dat'
const root = resolve(import.meta.dir, '..')
const target = join(root, 'crates', 'core', 'data', 'public_suffixes.txt')

const response = await fetch(SOURCE)
if (!response.ok) {
  throw new Error(`${SOURCE} answered ${response.status}`)
}
const text = await response.text()

const begin = text.indexOf('// ===BEGIN ICANN DOMAINS===')
const end = text.indexOf('// ===END ICANN DOMAINS===')
if (begin < 0 || end < begin) {
  throw new Error('the ICANN section was not found: the format of the list changed')
}

// Names in other scripts are written in Unicode. A website name here is ASCII, so they could
// never match.
const rules = text
  .slice(begin, end)
  .split('\n')
  .map((line) => line.trim())
  .filter((line) => line !== '' && !line.startsWith('//'))
  .map((line) => line.split(/\s/)[0] ?? '')
  .filter((line) => /^[!*]?[\x21-\x7e]+$/.test(line))

if (rules.length < 5000) {
  throw new Error(`only ${rules.length} rules: the format of the list changed`)
}

const header = [
  `# ICANN section of the Public Suffix List, from ${SOURCE}`,
  `# Downloaded ${new Date().toISOString().slice(0, 10)} by scripts/update-psl.ts. Do not edit by hand.`,
  '# Published under the Mozilla Public License 2.0: https://mozilla.org/MPL/2.0/',
]
writeFileSync(target, [...header, ...rules, ''].join('\n'))
console.log(`wrote ${rules.length} rules to ${target}`)
