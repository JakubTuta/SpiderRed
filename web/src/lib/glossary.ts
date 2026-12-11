/** One word or idea that SpiderRed explains in plain language. */
interface GlossaryEntry {
  /** The word as people see it, for example "Router". */
  term: string
  /** The question that names the "?" button for screen readers, for example "What is a router?". */
  question: string
  /** One or two short sentences. Shown in the small tip and on the Learn page. */
  short: string
  /** More detail. Shown on the Learn page only. */
  more?: string
  /** Other words people may type when they look for this one. Lower case. */
  aliases?: readonly string[]
}

const ENTRIES = {
  router: {
    term: 'Router',
    question: 'What is a router?',
    short:
      'The router is the box that connects your home to the internet. It gives every device its address.',
    more: 'Your internet provider usually gives you one. It often makes your Wi-Fi too. SpiderRed shows it as "Your router".',
    aliases: ['modem', 'gateway', 'wi-fi box'],
  },
  'ip-address': {
    term: 'IP address',
    question: 'What is an IP address?',
    short:
      'An IP address is like a house number. It tells other devices where to find this device on your network.',
    more: 'At home these numbers often start with 192.168. Your router hands them out, and they can change from time to time.',
    aliases: ['ip', 'address', 'number'],
  },
  'hardware-address': {
    term: 'Hardware address',
    question: 'What is a hardware address?',
    short:
      "A hardware address is a number built into a device's network chip. It works a bit like a serial number.",
    more: 'It looks like aa:bb:cc:dd:ee:ff. SpiderRed uses it to tell your devices apart.',
    aliases: ['mac', 'mac address', 'serial number'],
  },
  'private-address': {
    term: 'Private address',
    question: 'What is a private address?',
    short:
      'Some phones and laptops change their hardware address on purpose, so they cannot be tracked. The same device may show up more than once.',
    more: 'If a phone shows up twice, use "Same device as…" on the Devices page to combine the two entries.',
    aliases: ['random mac', 'randomized', 'randomised', 'mac randomization'],
  },
  'network-range': {
    term: 'Network range',
    question: 'What is a network range?',
    short:
      'The network range is the group of addresses your home network uses. Every device at home has an address inside it.',
    aliases: ['subnet', 'cidr', 'netmask'],
  },
  'name-server': {
    term: 'Name server (DNS)',
    question: 'What are name servers?',
    short:
      'Also called DNS. They turn website names like example.com into the numbers computers use to find them.',
    aliases: ['dns', 'domain name system', 'resolver'],
  },
  'name-lookup': {
    term: 'Name lookup',
    question: 'What is a name lookup?',
    short:
      'Before a program opens a website, it asks a name server where that name lives. This question is called a name lookup.',
    more: 'SpiderRed sees these questions on this PC. It uses the answers to guess which website a program is talking to.',
    aliases: ['dns lookup', 'lookup', 'query'],
  },
  'website-name': {
    term: 'Website name',
    question: 'How does SpiderRed know website names?',
    short:
      'SpiderRed learns names from the lookups your programs make. Several websites can share one address, so a name is a guess.',
    aliases: ['host', 'hostname', 'domain', 'site'],
  },
  cdn: {
    term: 'Delivery network (CDN)',
    question: 'What is a delivery network?',
    short:
      'A delivery network keeps copies of websites and videos in many places. That way they reach you faster.',
    more: 'Many websites use one. A program can seem to talk to a company you do not know, when it is only fetching a page or a video.',
    aliases: ['cdn', 'content delivery network', 'akamai', 'cloudflare', 'fastly', 'cloudfront'],
  },
  cloud: {
    term: 'Cloud',
    question: 'What is the cloud?',
    short:
      'The cloud means computers owned by a company that you reach over the internet. Your photos or files may be kept there.',
    aliases: ['cloud storage', 'backup', 'sync', 'onedrive', 'dropbox', 'google drive'],
  },
  'download-upload': {
    term: 'Download and upload',
    question: 'What are downloads and uploads?',
    short: 'A download is data coming to your PC. An upload is data going out from it.',
    aliases: ['received', 'sent', 'down', 'up'],
  },
  'data-amounts': {
    term: 'Data amounts (MB, GB)',
    question: 'What do MB and GB mean?',
    short:
      'Data is counted in bytes. A megabyte (MB) is about a million bytes, and a gigabyte (GB) is a thousand megabytes.',
    aliases: ['mb', 'gb', 'kb', 'bytes', 'megabyte', 'gigabyte'],
  },
  speed: {
    term: 'Speed',
    question: 'How is speed shown?',
    short:
      'Speed is how much data moves each second, for example 2.3 MB/s. A higher number means the program is downloading or uploading faster.',
    aliases: ['mb/s', 'rate', 'fast', 'slow', 'bandwidth'],
  },
  wifi: {
    term: 'Wi-Fi',
    question: 'What is Wi-Fi?',
    short:
      'Wi-Fi connects devices to your router without a cable. Phones, laptops and TVs often use it.',
    aliases: ['wireless', 'wlan', 'wifi'],
  },
  'wifi-band': {
    term: 'Wi-Fi band (GHz)',
    question: 'What is a Wi-Fi band?',
    short: 'Wi-Fi comes in two bands. 2.4 GHz reaches further, and 5 GHz is faster.',
    more: 'A device near the router is often on 5 GHz. A device far away may use 2.4 GHz. The signal says how well the device hears the router: the stronger, the better.',
    aliases: ['2.4 ghz', '5 ghz', 'ghz', 'signal', 'band', 'signal strength'],
  },
  'router-reading': {
    term: 'Reading your router',
    question: 'What does reading my router do?',
    short:
      'SpiderRed can ask your router which devices are connected, and how. It only reads and never changes your router.',
    more: 'Few routers allow this, and some internet providers lock it. SpiderRed keeps the router password locked, so only its background helper can open it. You can forget the router at any time.',
    aliases: ['router login', 'router password', 'router connector', 'router api'],
  },
  cable: {
    term: 'Cable (Ethernet)',
    question: 'What is a cable connection?',
    short:
      'A cable connects a device to your router with a network cable. It is usually faster and steadier than Wi-Fi.',
    aliases: ['ethernet', 'lan', 'wired'],
  },
  online: {
    term: 'Online',
    question: 'What does online mean?',
    short: 'A device counts as online if SpiderRed saw it on your network in the last 10 minutes.',
    aliases: ['offline', 'present', 'at home', 'seen'],
  },
  'background-helper': {
    term: 'Background helper',
    question: 'What is the background helper?',
    short:
      'The background helper is a small Windows service. It starts with Windows and keeps watching your network when the window is closed.',
    more: 'Some details, like how much data each program uses, are only visible to a helper with extra rights. It only looks and never changes your network.',
    aliases: ['service', 'helper', 'windows service'],
  },
  program: {
    term: 'Program',
    question: 'Why are programs shown by file name?',
    short:
      'SpiderRed knows a program by the name of its file, for example msedge. Another program could use the same file name.',
    aliases: ['app', 'application', 'exe', 'file name', 'process'],
  },
  'service-host': {
    term: 'Windows service host (svchost)',
    question: 'What is svchost?',
    short:
      'Windows runs many of its small helper tasks inside one program called svchost. SpiderRed cannot tell which task is talking.',
    aliases: ['svchost', 'service host', 'windows service', 'services'],
  },
  updates: {
    term: 'Updates',
    question: 'What are updates?',
    short:
      'Updates fix problems and add features. Windows and many programs download them in the background.',
    aliases: ['update', 'windows update', 'patch', 'upgrade'],
  },
  'ads-and-statistics': {
    term: 'Ads and statistics',
    question: 'What are ads and statistics services?',
    short:
      'Many web pages load small services that show ads or count visitors. They can show up in the list next to the site you opened.',
    aliases: ['ads', 'advertising', 'analytics', 'tracking', 'tracker', 'telemetry'],
  },
  tray: {
    term: 'Tray',
    question: 'What is the tray?',
    short:
      'The tray is the area with small icons next to the clock. SpiderRed keeps running there when you close its window.',
    aliases: ['system tray', 'notification area', 'taskbar'],
  },
  'whole-home-use': {
    term: 'Whole home use',
    question: 'What is whole home use?',
    short:
      'Your router counts all the data that goes in and out of your home. SpiderRed shows that count when your router shares it.',
    aliases: ['router counters', 'upnp', 'household', 'whole home'],
  },
  'search-my-network': {
    term: 'Search my network',
    question: 'What does Search my network do?',
    short:
      'SpiderRed asks each address at home whether a device is there. The messages are tiny and stay inside your home.',
    aliases: ['discovery', 'scan', 'sweep', 'arp'],
  },
  'home-name-server': {
    term: 'Home name server',
    question: 'What is the home name server?',
    short:
      'It makes this PC the place where devices at home ask for website names. SpiderRed passes each question on and counts who asked.',
    more: 'It never changes an answer. It is off until you set it up on the Blocking page.',
    aliases: ['dns sensor', 'name lookups of other devices', 'dns forwarder', 'dns relay'],
  },
  'device-name-server': {
    term: 'Name server setting on a device',
    question: 'How do I make one device use this PC for names?',
    short:
      'Every phone, tablet and PC lets you type which name server it uses, in the settings of its Wi-Fi network.',
    more: 'When your router does not let you change it, the home name server setup lists the steps for Windows, Android, iPhone, Mac and TVs.',
    aliases: ['manual dns', 'static dns', 'change dns', 'private dns'],
  },
  'backup-name-server': {
    term: 'Backup name server',
    question: 'What is a backup name server?',
    short:
      'A device can know two name servers. It asks the second one when the first does not answer.',
    more: 'Keep your router as the backup. Then devices keep working when this PC sleeps or SpiderRed stops.',
    aliases: ['secondary dns', 'second dns', 'fallback dns'],
  },
  dhcp: {
    term: 'Address handout (DHCP)',
    question: 'What is DHCP?',
    short:
      'DHCP is how your router gives each device its address when it joins. The router can also tell devices which name server to use.',
    more: 'You can ask the router to always give one device the same address. This is called a reserved address.',
    aliases: ['dhcp', 'reserved address', 'static address', 'fixed address'],
  },
  'ip-version': {
    term: 'IPv6',
    question: 'What is IPv6?',
    short: 'IPv6 is a newer kind of address. Many networks use it next to the older kind.',
    more: 'A device can ask an IPv6 name server and skip the home name server on this PC.',
    aliases: ['ipv4', 'newer address'],
  },
  'encrypted-dns': {
    term: 'Encrypted name lookups',
    question: 'What are encrypted name lookups?',
    short:
      'Some browsers and phones send their lookups in a locked envelope straight to a company. SpiderRed cannot see those.',
    aliases: ['doh', 'dot', 'dns over https', 'private dns', 'secure dns'],
  },
  connection: {
    term: 'Connection',
    question: 'What is a connection?',
    short:
      'A connection is one open line between a program and another computer. A program can have many at once.',
    aliases: ['tcp', 'socket', 'session'],
  },
} as const satisfies Record<string, GlossaryEntry>

/** The name of a glossary entry, for example `'router'`. */
export type GlossaryId = keyof typeof ENTRIES

/** Every word SpiderRed explains. This is the one place where the explanations live. */
export const GLOSSARY: Record<GlossaryId, GlossaryEntry> = ENTRIES

/** All entry names, in the order the Learn page lists them: by term, ignoring case. */
// `Object.keys` forgets the key type. The keys of `GLOSSARY` are exactly `GlossaryId`.
const ALL_IDS = Object.keys(GLOSSARY) as GlossaryId[]
export const GLOSSARY_IDS: readonly GlossaryId[] = ALL_IDS.sort((a, b) =>
  GLOSSARY[a].term.localeCompare(GLOSSARY[b].term, 'en', { sensitivity: 'base' }),
)

/**
 * The entries that match what a person typed, in list order. Matches any part of the term, the
 * other words, the question or the text, ignoring case. Nothing typed matches everything.
 */
export function searchGlossary(query: string): GlossaryId[] {
  const needle = query.trim().toLowerCase()
  if (needle === '') return [...GLOSSARY_IDS]
  return GLOSSARY_IDS.filter((id) => {
    const entry = GLOSSARY[id]
    const haystack = [
      entry.term,
      entry.question,
      entry.short,
      entry.more ?? '',
      ...(entry.aliases ?? []),
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(needle)
  })
}
