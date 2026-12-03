# Changelog

All notable changes are recorded here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [Semantic Versioning](https://semver.org/) once releases start.

## [Unreleased]

### Added

- **SECURITY.md** tells how to report a security problem in private, how SpiderRed is built to stay safe, and what it cannot protect against.
- **Check for new versions** in Settings, on by default. Once a day SpiderRed asks GitHub whether a newer version exists and, if so, shows one Windows notification. Settings then offers **Install version …**, and **Check now** looks right away. SpiderRed never installs anything without you pressing a button, and checks that an installer is genuine before it starts it. It sends nothing about you or your network, and turning the switch off stops the daily look.
- A **home name server** (advanced, off by default). It needs the background helper and a change in your router: this PC becomes the place where devices at home ask for website names. SpiderRed passes every question on to the name server this PC already uses, never changes an answer, and counts how often each device asked for which name. If it stops or the PC sleeps, devices use their backup name server. The **Name lookups** page (shown only while it is on) tells which devices ask, which seem to go around it, and what each device looked up. Set it up in Settings with **Set up…**. The counts are history: they follow **Keep history for** and **Delete history** removes them. Nothing is sent to the internet.
- **Your week** at the top of the Overview. It sums up the last seven days in plain words: how much data this PC used, whether that is more or less than the week before, the programs and websites that used the most, and any new devices. Below it, **Worth a look** lists up to five things that happened or that you can do, each marked News or Tip. Nothing there is a warning. SpiderRed keeps its own words, so no data leaves your PC.
- A **welcome** the first time you open SpiderRed. Four short steps: what SpiderRed does and never does, that it is for your own network, your choices (Search my network, new-device notes, the weekly summary), and where things are. It shows once for each Windows user. **Show the welcome again** on the Help page brings it back.
- A **weekly summary** in Settings (**Send me a weekly summary**, off by default). Once a week, on Monday or the first day after that when SpiderRed is running, Windows shows a short note: how much data this PC used, how that compares with the week before, and new devices. It comes between 9 in the morning and 9 in the evening, only while the app is running in the tray, and never twice for the same week. When you switch it on, the first note comes next week. The same summary is always at the top of the Overview.
- **What is this?** buttons next to programs and websites in Activity and History. SpiderRed explains common ones in plain words, for example that Microsoft Edge Update keeps Edge up to date. For a program it does not know, it shows what the program file says about itself, marked as not checked. These descriptions are saved with your history and deleted with it. In History, the many servers of one site, such as YouTube, now count as one site.
- A **Help** page that explains the words SpiderRed uses ("router", "IP address", "name server" and more) in plain language, with a box to find a word. The small "?" buttons next to those words show the same explanations.
- A **History** page. It shows how much data this PC and your whole home used over the last hour, day, week, month or year, which programs and websites used the most, and when each device was online. It fills in while SpiderRed runs. Time SpiderRed was not running shows as "not measured", never as zero.
- **Keep history for** in Settings: 1 week, 1 month (the default), 3 months or 1 year. A shorter time deletes older history right away. **Delete history** removes everything SpiderRed saved about the past. Your devices and settings stay.
- Activity shows how fast each program is downloading and uploading, for example "Downloading 2.3 MB/s". This needs the background helper. Without it, the page says so calmly and still lists the connections.
- Activity names the websites programs talk to ("www.youtube.com") instead of just "Internet", when the program looked the name up on this PC. It is a guess and the page says so. Names are kept in memory for an hour.
- A background helper. SpiderRed now installs a small Windows service that starts with Windows and keeps watching your network when the window is closed. If the helper is missing or stops, the app runs the same watching by itself, so it keeps working. Installing now asks for administrator permission once. New-device notifications still appear, even when the helper runs without a screen.
- **Same device as…** on the Devices page: combine two entries that are really one device, for example a phone that changed its hardware address. The combined device keeps both addresses, the name you chose and the history of both. It cannot be undone yet.
- A Windows notification when a device you have not seen before joins your network, even while the window is closed to the tray. It has its own switch in Settings (**Tell me about new devices**, on by default). SpiderRed stays quiet about the devices that are already there when it first looks.
- Overview shows **Whole home internet use**: how fast everyone at home is downloading and uploading right now, read from the router's own counters. It needs **Search my network** and a router that shares these counters (many do). If yours does not, the page says so calmly.
- Devices now say who made them ("Made by Samsung") and what they probably are ("Looks like a phone"), with an icon. It is a guess, and the app says so. Phones that use a private address have no maker to show.
- Smart TVs, speakers, printers and many other devices now show the name and model they report about themselves. With **Search my network** on, SpiderRed asks each one for its short "business card" (a small web page inside your home) once an hour at most.
- Device names. With **Search my network** on, SpiderRed also asks devices what they are called and shows that name (and the model, when the device tells it), for example "Living Room TV". A name you choose always wins. The questions stay inside your home.
- Settings page with **Search my network** (off by default). When it is on, SpiderRed asks every address on your home network if a device is there, so the Devices page lists everything, not only devices this PC talked to. The messages stay inside your home.
- Project foundation: repository, licenses (MIT OR Apache-2.0), roadmap, decisions log, contributor standards, README.
- Desktop app (Tauri) with a tray icon, close-to-tray and single-instance behavior.
- Overview screen: how this PC is connected, its address, the router and name servers.
- Devices screen: devices seen on the network, saved between runs, with names you can set.
- Activity screen: programs on this PC that are using the network right now.
- Live updates: screens refresh by themselves when something changes.
- Windows installer (`bun run build`): per-user, no administrator prompt, desktop shortcut, optional start with Windows (tray only).
- Local-only HTTP API (`/api/v1`) with Host and Origin checks, and a standalone `spiderred-service` for development.

### Changed

- The background helper now starts on a PC that does not have the Visual C++ runtime installed. Before, it needed that runtime and could not start without it.
- The app now checks that the program it is about to talk to really is the SpiderRed background helper before it sends its secret code. If the helper left an old connection file behind and another program took its place, the app ignores it and runs the watching by itself.
- The background helper no longer trusts a data folder that another Windows user made before it first ran. Such a folder, a link to another place, or a file with that name is moved aside and a new locked folder is made. Updating SpiderRed also keeps your start-with-Windows choice now.
- **Keep history for** now keeps whole days. One week means the seven days before today and today itself, instead of the last 168 hours.
- Website names now stay on this PC as part of the history, together with how much data each used. Before, they were kept in memory for an hour only. SpiderRed never saves the address of a website, and never what was sent or received. **Delete history** in Settings removes the names.
- SpiderRed's background program now answers only its own window. Every request carries a secret code that changes each time it starts, so a web page or another program cannot ask it questions.
- A device now counts as "Online" if it was seen in the last 10 minutes, so it no longer flickers offline when it is quiet.
