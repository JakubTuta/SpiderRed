import type { IconName } from '@/components/kit/icon'

/** A question people ask about SpiderRed, with a short answer in plain words. */
export interface Question {
  id: string
  question: string
  /** One paragraph each. */
  answer: readonly string[]
}

/** Steps for something people want to do. Each step is one short sentence or two. */
export interface HowTo {
  id: string
  /** The icon on the card. */
  icon: IconName
  title: string
  steps: readonly string[]
}

export const HOW_TOS: readonly HowTo[] = [
  {
    id: 'find-devices',
    icon: 'devices',
    title: 'How do I find every device on my network?',
    steps: [
      'Open Devices.',
      'Check that "Search my network" is on in Settings. SpiderRed then asks every address at home who is there. A search takes a minute or two. Press Search now to look again at once.',
      'Press a device on the map or in the list, then Rename, to give it a name. Phones, TVs and speakers are easier to tell apart that way. Open the device page to see everything SpiderRed knows about it.',
      'A device that is switched off or asleep may not answer. Come back later, or choose "Away" to see the ones that went quiet.',
    ],
  },
  {
    id: 'block-ads',
    icon: 'shield',
    title: 'How do I block ads for the whole home?',
    steps: [
      'Open Blocking and switch on "Block ads and trackers for the whole home". It needs a Windows administrator.',
      'Under "Home name server" press "Open the setup guide" and follow the steps, so your devices ask this PC for names. It needs a change in your router or on each device.',
      'The card shows how many lookups were blocked and how many online devices ask this PC. A device that does not ask this PC is not covered.',
      'If a website stops working, type it under "Why is this blocked?". SpiderRed says what blocks it, and you can always allow it.',
      'Keep this PC on while devices use it.',
    ],
  },
  {
    id: 'block-at-night',
    icon: 'ban',
    title: 'How do I stop a device at night?',
    steps: [
      'Set up the home name server first. See "How do I block ads for the whole home?".',
      'Open Devices, open the device and press "Stop its internet…". You can also press "New rule" on the Blocking page.',
      'On the "When?" step choose "On set days and times", pick the days and type two times, like 22:00 and 06:00.',
      'On the last step keep "Watch first" chosen to try it. Change the rule to acting later on the Blocking page.',
      'Keep this PC on. While it is off, the device asks the router and is not blocked.',
    ],
  },
  {
    id: 'what-is-program',
    icon: 'programs',
    title: 'What is this program that uses the internet?',
    steps: [
      'Open Programs. The programs that move the most data are at the top. Type in the search box to find one.',
      'Press the question mark next to a name to read what it is and who made it. SpiderRed says how sure it is.',
      'If you still do not know it, look up its file name on the internet before you block it.',
    ],
  },
  {
    id: 'watch-live',
    icon: 'feed',
    title: 'How do I see what is happening on my network right now?',
    steps: [
      'Open Live feed. Every new connection, website lookup and block shows up as a line, newest first.',
      'Press Pause to stop the list while you read. Press Resume to go on.',
      'Choose Connections, Lookups, Blocked, Data or Devices to see one kind of line. Type in the search box to find a program, a website or a device.',
      'Each line shows the address, the port and how much data moved.',
      'Lines about other devices need the home name server. SpiderRed keeps the lines in memory only, so they are gone when it restarts.',
    ],
  },
  {
    id: 'internet-slow',
    icon: 'speed',
    title: 'Why is my internet slow?',
    steps: [
      'Open Speed and quality. The chart shows how much data moves right now. If your router shares it, you see the whole home, not just this PC.',
      'Look at the quality cards on the same page. They say if the trouble is in your home (Wi-Fi or cable to the router) or beyond your router, with your internet provider.',
      'In the SpiderRed app, press Test my speed on that page. It takes about 20 seconds and uses some of your data allowance. Compare the result with what your provider promises.',
      'Open Programs. A program near the top that is downloading a lot can slow everything else down.',
      'Open Devices and look for a device that is online and busy, such as a TV that is streaming.',
      'Restart your router if nothing stands out. Wait a minute and look again.',
    ],
  },
]

export const QUESTIONS: readonly Question[] = [
  {
    id: 'slow',
    question: 'Will it slow down my internet?',
    answer: [
      'No. SpiderRed does not sit in the path of your traffic. While "Search my network" is on, it sends a few hundred tiny messages every 5 minutes.',
      'The home name server is the one exception. When it is on, the small "where is this website?" questions of your devices go through this PC. Pages and videos do not.',
    ],
  },
  {
    id: 'internet',
    question: 'Does SpiderRed connect to the internet?',
    answer: [
      'For a few things only, each from a fixed web address. Once a day the app asks GitHub whether a new version exists. You can switch this off in Settings. If you switch on a block list, the background helper downloads that list from its maker, now and then. And when you press Test my speed on Speed and quality, the app moves some test data to and from a Cloudflare server. It never does that by itself.',
      'None of these requests says who you are or anything about your network or devices. SpiderRed also sends a tiny ping to your router and to your name server to check the connection. You can switch that off in Settings. Everything else SpiderRed shows is read on your own PC and stays there.',
    ],
  },
  {
    id: 'helper',
    question: 'What is the background helper?',
    answer: [
      'It starts with Windows and keeps watching your network when the SpiderRed window is closed. Some details, like how much data each program uses, are only visible to a helper with extra rights. Installing it needs administrator permission, once.',
      'The helper only answers the SpiderRed window on this PC, and every request must carry a secret code that changes each time the helper starts. If it cannot start, SpiderRed still opens, but cannot show those details. Run the installer again to set it up.',
    ],
  },
  {
    id: 'tray',
    question: 'I closed the window and cannot find SpiderRed.',
    answer: [
      'It is still running in the system tray, next to the clock. Click the ^ arrow if you do not see its icon, then click the icon. You can also use the desktop icon or the Start menu.',
    ],
  },
  {
    id: 'search',
    question: 'What does "Search my network" do?',
    answer: [
      'It asks each address on your home network whether a device is there. A device that is awake answers with its hardware address. A search takes a minute or two and repeats every 5 minutes. Then it asks the devices it found what they are called.',
      'The messages are tiny and stay inside your home. It is on when you first install SpiderRed, and you can turn it off in Settings. If it is off, SpiderRed lists only devices this PC has talked to lately.',
    ],
  },
  {
    id: 'names',
    question: 'Where do the device names come from?',
    answer: [
      'The devices tell SpiderRed themselves when it asks, the same way they introduce themselves to a phone app or a printer list. If a device does not answer, it stays "Unnamed device" until you name it. A name you type always wins.',
    ],
  },
  {
    id: 'twice',
    question: 'One of my phones shows up twice. What can I do?',
    answer: [
      'Some phones use a different hardware address for each network, or change it from time to time, to protect your privacy. SpiderRed then sees two devices.',
      'Press "Same device as…" on one of them and pick the other. Both addresses are remembered. You cannot undo this yet, so check the two entries first. Entries marked "Private address" are the likely ones.',
    ],
  },
  {
    id: 'new-device',
    question: 'When does SpiderRed tell me about a new device?',
    answer: [
      'When it sees a device it has never seen before. It stays quiet the first time it looks at your network, because everything it finds then was already there. Phones that change their hardware address on purpose can look new each time. You can turn the messages off in Settings.',
    ],
  },
  {
    id: 'connection-quality',
    question: 'What is "Connection quality"?',
    answer: [
      'Every few seconds SpiderRed sends a tiny "are you there?" message (a ping) to your router and to the name server your PC uses to find websites. It times each answer and counts the ones that never come back. It sends nothing else and nothing about you. You can switch it off in Settings.',
      '"Good" means fast answers and nothing lost. "Poor" means slow answers, or a few lost. "Bad" means very slow, or many lost. If your router is the problem, the trouble is in your home: try moving closer, or use a cable. If only the internet is slow, the cause is beyond your router, often your internet provider.',
      'Some routers and servers ignore pings on purpose. SpiderRed then says "Does not answer pings" and does not call the connection bad.',
    ],
  },
  {
    id: 'whole-home',
    question: 'What is "Traffic right now"? Why is it lower than my speed test?',
    answer: [
      'A chart on Speed and quality of how much data moved in the last ten minutes. The bar at the bottom of the window shows the latest number. It is what is moving at this moment, not your top speed. Most of the time nothing needs the full speed, so the number is small. The speed test pushes data as fast as it can for a few seconds, so it shows the most your line can do.',
      '"This PC" counts what the network adapter of this PC sends and receives. It needs no special rights and is not saved.',
      'Your router counts all the data that goes in and out of your home. If it shares that count, "Whole home" shows how fast the whole household uses the internet, not just this PC. SpiderRed only asks your own router, and only while "Search my network" is on. Many routers do not share this. Then the page says so, and that is normal.',
    ],
  },
  {
    id: 'no-website-name',
    question: 'Why does a program show only an address and no website name?',
    answer: [
      'SpiderRed learns website names from lookups, not from your traffic. Before a program opens a website, it asks Windows "where is this name?". SpiderRed sees that question and remembers the answer. When the program connects to that address, it shows the name.',
      'Some programs ask in their own way, and Windows never hears the question. Browsers such as Chrome, Edge, Brave and Vivaldi do this, and so do apps built on them. SpiderRed then knows only the address. HTTPS is not the reason: it hides the page and what you type, not who you connect to. To name those websites SpiderRed would have to read your traffic, and it never does.',
      'Programs that ask Windows, such as most other programs on your PC, get names by themselves. A name is also missing for a connection that was open before SpiderRed started, or whose lookup was more than an hour ago.',
    ],
  },
  {
    id: 'website-names',
    question: 'How does SpiderRed know the website names?',
    answer: [
      'When a program wants to open a website, it first asks "where is this name?". SpiderRed sees those questions and remembers which address belongs to which name. When the program connects to that address, SpiderRed shows the name.',
      'It is a good guess, not a promise. Several websites can share one address, and some programs ask in a way SpiderRed cannot see. Then it says "Internet". The name is kept for an hour in memory. History saves the name and how much data it used, never the address.',
    ],
  },
  {
    id: 'history',
    question: 'How long does SpiderRed keep history? How do I delete it?',
    answer: [
      'One month, unless you choose one week, three months or one year under "Keep history for" in Settings. Choosing a shorter time deletes the older history right away. "Delete all history" in Settings removes all of it. Your devices and their names stay.',
      'For each minute, hour and day it saves how much was downloaded and uploaded, the names of the programs and websites that used it, and how long each device was online. It never saves what was sent or received.',
    ],
  },
  {
    id: 'name-server',
    question: 'What is the home name server?',
    answer: [
      'An advanced choice on the Blocking page, off until you set it up. Before a device opens a website, it asks a "name server" where that website lives. Normally that is your router. When you set up the home name server, your devices ask this PC instead. SpiderRed passes each question on to the name server this PC already uses and sends the answer back unchanged. It counts how often each device asked for each name. It never sees what a device does on the website.',
      'You need the installed SpiderRed with its background helper, a home network that Windows calls "private", and either a router that lets you change the name server it hands out, or a few minutes to set it by hand on each device you want to see. This PC has to stay on. If it sleeps, devices use their backup name server, which should be your router.',
      'Some phones and browsers send their questions straight to a company and skip this PC. The page shows which devices asked and which did not.',
    ],
  },
  {
    id: 'undo-name-server',
    question: 'How do I undo the home name server?',
    answer: [
      'Turn it off on the Blocking page. SpiderRed closes the way in on this PC and removes the two Windows firewall rules it added. Then change your router back, so it hands out its own name server again. Until you do, your devices use their backup name server, so they keep working. Uninstalling SpiderRed removes the firewall rules too.',
    ],
  },
  {
    id: 'router',
    question: 'Can SpiderRed read my router?',
    answer: [
      'Only if your router lets a program ask it. Most home routers do not, and many that come from an internet provider are locked. Today SpiderRed knows one make, Halny (also sold as Fibrain), and that part has not been tried on a real Halny yet.',
      'To find out, open Settings, find "Read my router" under "Advanced" and press Connect…. You need the user name and password the router wants. If the router says no, nothing is saved and nothing changes. SpiderRed only reads and never changes your router. The password is kept locked, so only the background helper can open it, and you can forget it at any time. The router is asked over your home network without a lock, so another device at home could read the login while it travels.',
    ],
  },
  {
    id: 'online',
    question: 'What does "Online" mean? Can it see what is on my phone?',
    answer: [
      'Online means SpiderRed saw the device on your network in the last 10 minutes. It can see that a phone exists and that it is online. It cannot see inside it.',
    ],
  },
]
