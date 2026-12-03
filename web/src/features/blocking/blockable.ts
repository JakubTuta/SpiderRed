/** The three names SpiderRed gives to traffic that does not come from a program with a name. */
const NOT_PROGRAMS = ['windows system', 'protected program (needs admin)', 'unknown program']

/** Whether a name on the Activity page is a program a rule can be about. */
export function isBlockable(program: string): boolean {
  return !NOT_PROGRAMS.includes(program.toLowerCase())
}
