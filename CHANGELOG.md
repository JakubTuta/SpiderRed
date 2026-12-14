# Changelog

All notable changes are recorded here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [Semantic Versioning](https://semver.org/). 1.0.0 is the first full version.

## [Unreleased]

## [1.1.3] - 2026-12-14

### Added

- **Live feed › Open now**: a list above the lines of what is connected right now, one row for each program and place. It says when SpiderRed saw it open, how long it has been open and how much data moved, updates by itself, can be searched, and stops when you press **Pause**. A connection that was already open when SpiderRed started says "Before" and "At least", because it opened earlier.
- When a program looks up website names in its own way (browsers such as Chrome, Edge, Brave and Vivaldi do), the Live feed now says why its rows only have an address.
- **Settings › History** says about how big the history file is, next to **Delete all history**.

### Fixed

- Clicking the notification about a new device now opens SpiderRed on that device's page (on the list of devices when several joined at once). It works while the notification is still on the screen; Windows does not report a click once the notification has moved to the notification list. Notifications about paused blocking, a stopped name server and the weekly summary open their page the same way.

## [1.1.2] - 2026-12-11

### Changed

- **Speed right now** is now **Traffic right now**, and the bottom bar says **Now** before its two numbers. They show what this PC moves at this moment, which is low when nothing needs the full speed, so they no longer look like a wrong speed next to the speed test. Their help text says so, and the speed test says it measures the most your internet can do.

## [1.1.1] - 2026-12-11

### Fixed

- **Install** in Settings now works. Versions 1.0.0 and 1.1.0 trusted a different key than the one the releases are signed with, so they found the new version but refused to install it ("The new version could not be installed"). Download this version from the Releases page and run it once; every update after that installs from the app.

## [1.1.0] - 2026-12-11

### Added

- **Settings › Speed**: show every speed in bytes (MB/s) or in bits (Mbit/s), and choose how often SpiderRed reads the speed of this PC (every 1, 2, 5 or 10 seconds). The speed chart still covers the last ten minutes.
- **Programs**: click a column title (Program, Download, Upload, Lines) to sort. It starts with the biggest download; click again to turn the order round.
- The page of **This PC** now has what the other pages have: its speed right now, the programs that use the network, the data used this week and the programs that used the most.
- The new mask picture is now the icon of the window, the tray, the installer and the menu.

### Changed

- The window opens at 1280 by 720, in the middle of the screen, and smaller only if the screen is.
- **Collapse menu** is now at the top of the menu.
- The list of device makers and the list of website endings were refreshed, so more devices and websites get the right name.

### Fixed

- On the **Devices** map, picking a device no longer moves the dots. Each device keeps its place.
- **Test my speed** asks once more when the very first request gets no answer, instead of stopping after a second or two.

## [1.0.0] - 2026-12-11

### New look

- A new look for the whole app: a calmer light and dark theme, a menu on the left with nine pages (Home, Devices, Programs, Speed and quality, Live feed, The past, Blocking, Learn, Settings) and a bar at the bottom with speed, devices, connection, blocking, a light and dark switch and your alerts. The old page names still open the right page.
- **Devices** has a map of your home next to the list, with a panel for the device you pick.
- **The past** has one range switch, usage for this PC or the whole home, and when devices were home. Striped bars mean "not measured", which is not zero.
- **Blocking** is one page: the state, the ad blocker with a 7-day chart, rules, "Why is this blocked?", block lists, the home name server and recent changes. One window with three steps makes a new rule, and a message with **Undo** follows.
- **Settings** gets a theme choice (Match Windows, Light, Dark), a **Search my network** switch, and keeping and deleting history, which moved here from The past.
- **Learn** has how-to cards, words explained and common questions. The welcome tour has four steps and a **Skip** button.
- The window keeps the Windows title bar. Text uses Segoe UI Variable.

### Added

- Desktop app with tray icon, close-to-tray and a single running copy; Windows installer; local-only API.
- Home, Devices and Usage pages in a menu on the left; screens refresh by themselves.
- Background helper (Windows service) that starts with Windows and keeps watching when the window is closed.
- **Search my network**: asks every address at home whether a device is there. On for a new install. **Search now** looks again at once, once a minute at most.
- **Block ads for the whole home**: one switch on Protection that turns on the home name server and a list of ads and trackers. It shows how many lookups it blocked and which websites most. **Why is a website blocked?** names the rule or list, and **Always allow** frees it. Blocked websites are marked in what a device looked up. A name that only leads to a blocked name is blocked too. While it is on, Firefox and iCloud Private Relay are told to keep their private lookups off on this network. Switching a list on or off can be undone.
- **Details** page for one device: its names and where each came from, addresses, what it offers on the network, when it was online and which websites it asked for.
- Device names, makers ("Made by Samsung") and kinds ("Looks like a phone"), read from the devices themselves. A name you choose wins.
- **Read my router** in Settings shows at once only for a router that SpiderRed can read. For any other it sits under **More**.
- Windows notification when a new device joins (**Tell me about new devices**).
- **Same device as…**: combine two entries that are one device.
- **Internet speed right now** on Home: a chart of the last 10 minutes for this PC, and for the whole home when the router shares its counters.
- **Connection quality** on Home: how fast and reliable the way to your router and to the internet is, and what it means. Past results are on **Usage › Past**. Can be switched off in **Settings**.
- **Test my speed** on Home: measures download, upload and delay with a Cloudflare test server, only when you press it, and says in words what the speed is good for. Past tests are on **Usage › Past**.
- **Usage › Now** shows the busiest programs first with their speed, a total for this PC, a search box and the website names programs talk to.
- **Usage › Past**: data used by this PC and the whole home, top programs and websites, and when each device was online. **Keep history for** and **Delete history** are at the bottom.
- **What is this?** buttons explain about 480 common programs and websites in plain words. Names it does not know are put together by owner (`example.com`), and a name from a block list you switched on is marked as ads or tracking, also in **Your week**. The **Block** button of a service lists the names behind it. **Usage › Past** says what the data was used for (video, updates, games).
- **Help** page with six how-to guides, the words SpiderRed uses and answers to common questions.
- **Your week** and **Worth a look** on Home; optional **weekly summary** notification; a **welcome** on first start.
- **Home name server** (advanced, off by default): devices ask this PC for website names. Sits on the Protection page with which devices ask this PC and what they looked up. Setup steps for Windows, Android, iPhone, Mac and TVs when the router cannot be changed.
- **Live** page: a line for each connection, website lookup, blocked lookup, bigger transfer and device that joins or leaves, in plain words, newest first. Pause, filter, search and see the address and port under **Details**. Kept in memory only.
- **Protection** page: block a program on this PC, a device at home, or websites. Watch first, timers, schedules, pause and undo. Needs the helper and a Windows administrator.
- **Block lists** (StevenBlack, HaGeZi Light, AdGuard DNS): off until switched on; the helper downloads them and keeps them fresh.
- **Read my router** (advanced): reads connected devices, cable or Wi-Fi and signal strength from Halny routers. Not yet tried on a real Halny.
- **Check for new versions** in Settings: once a day, and installs only when you press **Install**.
- **SECURITY.md**: how to report a problem and how SpiderRed stays safe.

### Changed

- A menu on the left with six pages: Home, Devices, Usage, Protection, Settings and Help. Old addresses still open the right page.
- **Search my network** is on Devices, the home name server is on Protection, and history choices are on Usage › Past. Settings keeps alerts, updates and the router.
- Home leads with how this PC is connected. Addresses are under **Network details**, and the reminder to use SpiderRed on your own network is in the welcome only.
- Devices can be searched, filtered by online and sorted by name. A device with a rule has **Edit rule** instead of no button.
- The tray menu says how blocking is doing and offers only the action that applies.
- Rule timing says "Until midnight". Counts say "A website was blocked 5 times". A device rule says this PC has to stay on.
- Android setup steps give the fixed address, router and prefix to type.
- **Search my network** is on for a new install.
- The helper downloads block lists itself, so they update when the app is closed or a standard user is signed in.
- All data is kept in a `data` folder inside the install folder, not in `C:\ProgramData`. An update keeps it and an older install moves in once.
- The install folder is closed to other accounts, and the helper refuses to start from a folder others can change.
- When the helper stops answering, the app waits for it and keeps the same history, instead of starting a second copy.
- Long history reads no longer hold up saving or other pages.
- **Keep history for** keeps whole days.
- Website names are kept as part of history, never the address.
- The helper answers only its own window, with a secret code that changes at every start.
- A device is "Online" if seen in the last 10 minutes.
- The helper starts on a PC without the Visual C++ runtime, and the app checks it is talking to the real helper before sending its secret code.

### Fixed

- Only a Windows administrator can switch the home name server on or off, and the factory router login is shown only to one.
- Router and This PC cannot be combined with another device. Undo and combine no longer put a rule on them.
- A router password that Windows cannot open now asks you to connect again. A wrong answer from an address no longer gets a password saved.
- A block on a program works again after its file comes back. A rule the database cannot read no longer stops the others.
- Block lists: a name that is a public ending (`co.uk`) is refused; hosts-file lines block only that name; byte-order marks and the line limit are read correctly; a copy that cannot be read is tried again.
- Home name server: one device cannot lock out others with idle connections or oversized messages; a slow name server no longer delays everyone; replies keep the extra record resolvers expect.
- Blocking page says when rules wait for the home name server instead of "Blocking is on".
- No search on a network that is not yours (hotel, office). **This is my network** adds one.
- Whole-home speed: no spike when the router restarts, no gap after every search, routers that print negative counters work.
- History: online time stops at the last answer, **Delete history** no longer lets the last minute come back, and cleanup no longer freezes SpiderRed.
- Devices: a hand-made neighbor entry no longer keeps a device online; old addresses are forgotten after a week; a device at home reached by its public IPv6 address is not counted as the internet.
- Large networks (more than 1,022 addresses) still reach the router and answer every device.
- The helper follows a change of time zone, rotates its log at 5 MB, and no longer fights a second copy for the network-use reading.
- Pages on `github.io` and Google album pictures are no longer labelled as GitHub and Google search.
- A request that is too big gets "too big" (413). The weekly summary says "about the same" when nothing changed.
- Switching off **Search my network** stops a running name search at once; other settings no longer start a new search.
- A connection is named after the device that is online when two devices had the same address.
