# Changelog

All notable changes are recorded here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [Semantic Versioning](https://semver.org/) once releases start.

## [Unreleased]

### Added

- Desktop app with tray icon, close-to-tray and a single running copy; Windows installer; local-only API.
- Overview, Devices and Activity pages; screens refresh by themselves.
- Background helper (Windows service) that starts with Windows and keeps watching when the window is closed.
- **Search my network**: asks every address at home whether a device is there. On for a new install.
- Device names, makers ("Made by Samsung") and kinds ("Looks like a phone"), read from the devices themselves. A name you choose wins.
- Windows notification when a new device joins (**Tell me about new devices**).
- **Same device as…**: combine two entries that are one device.
- **Whole home internet use** on the Overview, read from the router's counters when the router shares them.
- Activity shows speed per program and the website names programs talk to.
- **History** page: data used by this PC and the whole home, top programs and websites, and when each device was online. **Keep history for** and **Delete history** in Settings.
- **What is this?** buttons explain common programs and websites in plain words.
- **Help** page with the words SpiderRed uses and answers to common questions.
- **Your week** and **Worth a look** on the Overview; optional **weekly summary** notification; a **welcome** on first start.
- **Home name server** (advanced, off by default): devices ask this PC for website names. Adds the **Name lookups** page. Setup steps for Windows, Android, iPhone, Mac and TVs when the router cannot be changed.
- **Blocking** page: block a program on this PC, a device at home, or websites. Watch first, timers, schedules, pause and undo. Needs the helper and a Windows administrator.
- **Block lists** (StevenBlack, HaGeZi Light, AdGuard DNS): off until switched on; the helper downloads them and keeps them fresh.
- **Read my router** (advanced): reads connected devices, cable or Wi-Fi and signal strength from Halny routers. Not yet tried on a real Halny.
- **Check for new versions** in Settings: once a day, and installs only when you press **Install**.
- **SECURITY.md**: how to report a problem and how SpiderRed stays safe.

### Changed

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
