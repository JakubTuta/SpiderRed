# SpiderRed

**SpiderRed shows you, in plain words, what is happening on your home network.**

> **First full version.** SpiderRed 1.0 is the first complete version of the app. You can get it from the [Releases page](https://github.com/JakubTuta/SpiderRed/releases). New versions come as updates, and you choose when to install them.

## What is it?

Your home network is everything connected to your Wi-Fi or router: phones, laptops, TVs, game consoles, smart bulbs. Most people have no idea what is on it or what it is doing.

SpiderRed is a Windows app that answers simple questions, in everyday language:

- Which devices are on my network right now?
- Which programs on my PC are using the internet, and how much?
- Did a new device just join?
- Can I stop a program, a device or a website from using the network?

## What you will see

A menu on the left has every page. A bar at the bottom shows speed, how many devices are online, how the connection is, whether blocking is on, a light and dark switch, and your alerts.

- **Home**: a short sentence about how things are at home, the newest device if you have not named it yet, and your week in numbers.
- **Devices**: everything SpiderRed finds at home, on a map or in a list, with names you can change. Press **Search now** to look again. A device page shows everything SpiderRed knows about one device: its names, addresses, when it was home this week and which websites it asked for. A message tells you when a new device joins.
- **Programs**: which programs on this PC talk to the internet right now, busiest first, and to which websites. A **What is this?** line explains a program in plain words.
- **Speed and quality**: how fast this PC and your home use the internet right now, how steady the way to your router and to the internet is, and a speed test you start yourself.
- **Live feed**: what is connected right now (when each connection opened, how long it has been open and how much data it moved), and what is happening on your network, line by line, as it happens: a program opened a connection, a device looked up a website, a lookup was blocked, a device joined. You can pause it, filter it and search it. SpiderRed keeps these lines in memory only.
- **The past**: how much data this PC and your whole home used over a day, a week, a month or a year, which programs and websites used it, and when each device was home.
- **Blocking**: one switch blocks ads and trackers for the whole home. Type a website to see what blocks it, and allow it with one press. You can also stop a program on this PC, a device at home, or a website. Every rule can be watched first, paused and undone. Only a Windows administrator can block. Here you also find the advanced **Home name server**: your devices ask this PC where a website lives, which makes website blocking and block lists work for them.
- **Learn**: how-to guides, an explanation of every word SpiderRed uses, and answers to common questions. You can see the welcome tour again there.
- **Settings**: light or dark, how speeds are shown (bytes or bits) and how often they are read, what SpiderRed watches, how long it keeps history, your router, updates and what stays private.

## What it never does

- It never reads your messages, passwords or the pages you visit.
- It never sends information about you or your network anywhere. Everything stays on your computer.
- It never needs an account, a subscription or extra hardware.
- It never blocks or changes anything unless you ask. By default it only looks.

## Privacy promise

SpiderRed keeps a list of devices and a history: how much data was used, by which programs and websites, and when each device was online. It keeps this for one month unless you choose another time in **Settings**, then deletes it for good. If you set up the Home name server, it also counts how often each device asked for each website name. It never keeps the content of anything. The **Live feed** lists what just happened, but only in memory: it is gone when SpiderRed restarts.

SpiderRed asks the internet for a few things only, and each one is a fixed web address. Once a day the app asks GitHub whether a new version exists. You can switch this off. If you switch on a block list, the background helper downloads that list from its maker, now and then. When you press **Test my speed**, the app downloads and uploads some test data from a Cloudflare server, up to about 200 MB, and never without a click. None of these requests says anything about you, your network or your devices.

SpiderRed also tests your connection. Every few seconds it sends one tiny "are you there?" message (a ping) to your router, and one to the name server your PC uses to find websites. A ping carries no information about you. You can switch this off in **Settings**.

Everything SpiderRed saves lives in a folder called `data` inside the folder you installed it in. You can delete all history at any time in **Settings**.

## Use it only on your own network

SpiderRed is for networks you own or look after, like your home. Please do not use it on a network that is not yours. If other people live in your home, tell them the app is running. It can show which devices are active, and when each was at home. That can feel personal.

## What you need

- A PC with Windows 10 (version 22H2) or Windows 11.
- An administrator account to install it. Windows asks for permission once, to set up the background helper that lets SpiderRed see how much each program uses.
- The internet, only to download the installer.

## Install and run

1. **Get the installer.** Download the newest file ending in `-setup.exe` from the [Releases page](https://github.com/JakubTuta/SpiderRed/releases). Get it only from there. Developers who want to build it themselves: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
2. **Start it.** Double-click the file and click **Yes** when Windows asks to allow changes.
3. **If Windows says "Windows protected your PC".** The installer is not signed yet, so Windows is careful. Click **More info**, then **Run anyway**, but only for a file from the Releases page.
4. **Follow the setup window.** You can keep the suggested folder. The last page has three boxes: open SpiderRed, create a desktop icon, and start SpiderRed when you sign in to Windows (off unless you tick it).
5. **Use it.** The window opens and updates by itself. Open it again from the desktop icon or the Start menu.

Clicking the **X** does not stop SpiderRed. It keeps watching from the system tray, next to the clock. Click the tray icon to open the window. Right-click it and choose **Quit** to close the window for good. The background helper keeps running.

SpiderRed looks once a day for a new version and installs it only when you press **Install**. Your settings, names and history stay.

## Remove it

Open Windows **Settings**, then **Apps**, find **SpiderRed** and choose **Uninstall**. This removes the app and the background helper. A box in the uninstaller deletes what SpiderRed saved: the device names you chose, the devices it saw and your history.

## Questions

Open **Learn** in the app. It explains the words SpiderRed uses and answers the questions people ask most. How SpiderRed is built, what it can and cannot do, and how to report a problem privately are in [SECURITY.md](SECURITY.md).

## Credits

The list of makers comes from the IEEE Registration Authority, which publishes it for anyone to use. The list of website endings comes from the Public Suffix List.

## License

Free and open source, under either the MIT or the Apache 2.0 license, whichever you prefer.

---

*Developers: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).*
