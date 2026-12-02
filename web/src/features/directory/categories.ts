import type { ServiceCategory } from '@/api/generated/ServiceCategory'
import type { GlossaryId } from '@/lib/glossary'

/** How a kind of program or website is shown to people. */
interface CategoryInfo {
  /** Short words for the badge, for example "Web browser". */
  label: string
  /** A word on the Help page that explains this kind, when there is one. */
  word?: GlossaryId
}

/** Every kind the directory uses, in plain words. A new kind in Rust fails the build here. */
export const CATEGORIES = {
  browser: { label: 'Web browser' },
  windows: { label: 'Part of Windows' },
  updates: { label: 'Updates', word: 'updates' },
  security: { label: 'Security' },
  cloudStorage: { label: 'Online storage', word: 'cloud' },
  chat: { label: 'Chat and calls' },
  streaming: { label: 'Video and music' },
  games: { label: 'Games' },
  office: { label: 'Work and documents' },
  social: { label: 'Social media' },
  shopping: { label: 'Shopping' },
  search: { label: 'Search' },
  ads: { label: 'Ads and statistics', word: 'ads-and-statistics' },
  cdn: { label: 'Delivery network', word: 'cdn' },
  cloud: { label: 'Cloud service', word: 'cloud' },
  devices: { label: 'Devices and drivers' },
  developer: { label: 'Tools for programmers' },
  other: { label: 'Other' },
} as const satisfies Record<ServiceCategory, CategoryInfo>

/** The words and Help link for a kind. */
export function categoryInfo(category: ServiceCategory): CategoryInfo {
  return CATEGORIES[category]
}
