# SpiderRed

**SpiderRed shows you, in plain words, what is happening on your home network.**

> **Early development.** SpiderRed is a first test version. It already works and you can get it from the [Releases page](https://github.com/JakubTuta/SpiderRed/releases), but it will change a lot. It only looks at your network and never changes it.

## What is it?

Your home network is everything connected to your Wi-Fi or router: phones, laptops, TVs, game consoles, smart bulbs. Most people have no idea what is on it or what it is doing.

SpiderRed is a Windows app that answers simple questions:

- Which devices are on my network right now?
- Which programs on my PC are using the internet?
- Did a new device just join?

It answers in everyday language, not in technical terms.

## What you will see

- **Your week**, at the top of the first page: how much data this PC used in the last seven days, whether that is more or less than the week before, which programs and websites used the most, and any new devices. Below it, **Worth a look** lists up to five things that happened or that you can try. Each one is marked News or Tip. None of them is a warning.
- **Your network** at a glance: how this PC is connected, your router, and how many devices are around.
- **Devices**: a list of everything it finds. Many devices tell SpiderRed their own name, like "Living Room TV". You can also give each one a name you recognise. Names are remembered.
- **Activity**: which programs on this PC are talking to the internet or to other devices right now, how fast each one is going, and which websites they are talking to. A **What is this?** button next to a program or website explains it in plain words. For example, it says that "Microsoft Edge Update" keeps your browser up to date.
- **History**: how much data this PC and your whole home used over the last hour, day, week, month or year, which programs and websites used the most, and when each device was online.
- **Blocking**: stop a program on this PC from using the network. Press **Block…** next to a program on the Activity page. You can watch first (the rule is made, but nothing is stopped), block only for an hour or until tomorrow, or block on a schedule, like every night. You can pause all blocking for a while, and undo the last change. Only a Windows administrator can block, and SpiderRed will not block programs that Windows needs to work. Blocking needs the background helper.
- **Blocking a device**: stop one device at home from using the internet, for example the tablet at bedtime. On the **Devices** page press **Block internet…** next to it. You can block for good, for an hour, until tomorrow or on a schedule such as every night, and you can watch first. It works through the **Home name server**, so it only stops what the device asks this PC for, and it works with any router. SpiderRed will not block your router or this PC. If you combine two devices with **Same device as…**, the rule moves to the device that stays, and only a Windows administrator can do that.
- **Blocking websites**: stop the devices at home from opening a website. On the **Blocking** page press **Block websites…**, or press **Block…** next to a name on the **Name lookups** page. The rule can be for every device at home or for one device. You can watch first, see how often devices asked for the name last week, and always allow a name. This only works while the **Home name server** is on, and only for devices that use it. A device with its own name server is not stopped. It works the same way as blocking a program: only a Windows administrator can do it, and you can pause and undo it.
- **Setting a device by hand**: when your router does not let you change its name server (many routers from internet providers do not), the setup on the **Name lookups** page shows what to tap on Windows, Android, iPhone, Mac and TVs, so a device can use this PC for names without the router. Do this on the devices you want SpiderRed to see or block.
- **Read my router** (advanced, in **Settings**): if your router lets a program ask it, SpiderRed reads which devices are connected and whether each one is on a cable or on Wi-Fi, and how strong the Wi-Fi signal is. It also shows devices that never talked to this PC, with the names the router has for them. It only reads and never changes your router. Many routers do not allow this, and many that come from an internet provider are locked by the provider. Today SpiderRed can read Halny routers (also sold as Fibrain). That part was written from the maker's public papers and has not been tried on a real Halny yet.
- **Block lists**: stop many websites at once. On the **Blocking** page you can switch on well-known lists of websites that show ads or follow people around. Each list is off until you switch it on, and you can watch it first: it counts what it would block and blocks nothing. SpiderRed downloads the list you chose, and again every week, even when the app is closed. It downloads only these lists, from their makers, and sends nothing about you or your network. Each list shows who makes it and under which license, because a list belongs to its makers. A list can block a website you want, so you can always allow a name, and a rule that allows a name wins over a list. Lists work the same way as blocking websites: through the **Home name server**, for the devices that use it, and only a Windows administrator can switch them on.
- **Name lookups**, only if you set up the **Home name server** (advanced, see the questions below): which devices at home look up which website names, and which devices do not ask this PC at all.
- **Settings**: choices about how SpiderRed works: **Search my network**, **Tell me about new devices**, **Send me a weekly summary**, the advanced **Home name server**, and how long to **Keep history**. You can also delete all history there.
- **Help**: explains the words SpiderRed uses, like "router" and "IP address", with a box to find a word. It also has a short tour for new people. The tour opens by itself the first time you start SpiderRed, and you can open it again from **Help**.
- **A message when a new device joins.** Windows shows a small notification, even when the SpiderRed window is closed. You can switch this off in **Settings**.
- **A weekly summary**, if you switch it on. Once a week, Windows shows a short note about your last seven days. It is off until you turn it on in **Settings**. The same summary is always at the top of the first page.

Later versions will add: what each device talks to.

## What it never does

- It never reads your messages, passwords or the pages you visit.
- It never sends your information anywhere. Everything stays on your computer. The only thing SpiderRed asks the internet by itself is whether a new version exists (see the questions below).
- It never needs an account, a subscription or extra hardware.
- It never blocks or changes anything unless you ask. By default it only looks. Blocking a program on this PC, or a website or a list of websites for the devices that ask this PC for names, needs a Windows administrator, can be paused and undone, and ends when SpiderRed stops. (If you turn on **Search my network**, it also asks each address at home "is a device here?". If you set up the **Home name server**, other devices send their name questions through this PC and SpiderRed passes them on unchanged. See the questions below.)

## Privacy promise

SpiderRed keeps a small list of devices and which programs connect where. It also keeps a history: how much data was used, by which programs and websites, and when each device was online. It keeps this for one month unless you choose another time in **Settings**, and older history is deleted for good. For programs it does not know, it also saves what the program file says about itself, such as its description, so it can show it next to the history. If you set up the **Home name server**, it also keeps how often each device asked for each website name, for as long as you keep history. If you block websites, each rule also keeps how many lookups it stopped, and nothing about which names or devices. It does not keep the content of anything. There is no tracking and no advertising. Once a day SpiderRed asks GitHub whether a new version exists. That request says nothing about you, your network or your devices, and you can switch it off in **Settings**. You can delete all its history at any time in **Settings**.

## Use it only on your own network

SpiderRed is for networks you own or look after, like your home. Please do not use it on a network that is not yours. If other people live in your home, tell them the app is running. It can show which devices are active, and the History page shows when each device was at home. That can feel personal.

## What you need

- A PC with Windows 10 (version 22H2) or Windows 11.
- A few megabytes of free space.
- An administrator account to install it. Windows asks for permission once (see the questions below for why).
- That is all. You need the internet to download the installer, and not to install it.

## How to install and run it

**1. Get the installer.** Open the [Releases page](https://github.com/JakubTuta/SpiderRed/releases) and download the newest file whose name ends in `-setup.exe`, for example `SpiderRed_0.2.0_x64-setup.exe`. Download it only from there. (Developers who want to build it themselves: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).)

**2. Start it.** Double-click the file. Windows asks "Do you want to allow this app to make changes to your device?" Click **Yes**. SpiderRed needs this once, to set up its background helper.

**3. If Windows says "Windows protected your PC".** This is expected for now. SpiderRed is new and its installer is not signed yet, so Windows is careful. Click **More info**, then **Run anyway**. Do this only for a file you got from the Releases page. We plan to sign the installer as soon as we have a signing certificate.

**4. Follow the setup window.** Click **Next** through the steps. You can keep the suggested folder.

**5. Choose your options on the last page.** There are three tick boxes:

- **Run SpiderRed** opens the app when setup ends.
- **Create desktop shortcut** puts an icon on your desktop.
- **Start SpiderRed when I sign in to Windows** makes it start by itself every time you sign in, quietly in the background. It is off unless you tick it.

Click **Finish**.

**6. Use it.** The SpiderRed window opens with these pages: **Overview**, **Devices**, **Activity**, **History**, **Settings** and **Help**. A page called **Lookups** joins them if you set up the **Home name server**. They update by themselves.

### Opening it again

- Double-click the **desktop icon**, or open **SpiderRed** from the Start menu.
- If it is already running, opening it again just brings the existing window to the front.

### Closing it

- Clicking the **X** on the window does not stop SpiderRed. It hides the window and keeps watching from the system tray, the small icons next to the clock. If you do not see the icon, click the **^** arrow there.
- **Click the tray icon** to open the window again.
- To close the window app completely, **right-click the tray icon** and choose **Quit**. The background helper (see the questions below) keeps running, so SpiderRed keeps watching your network.

### Changing the start-with-Windows setting

Run the installer again and tick or untick the last box. You can also turn it off in Windows **Settings**, under **Apps**, then **Startup**.

### Updating

SpiderRed looks once a day for a new version. You can also press **Check now** in **Settings**. If there is one, Windows shows a small message and **Settings** says what is new. Nothing is installed until you press **Install**. Windows asks for permission once, as it did the first time. SpiderRed closes while the new version is put in place, then opens again. Your settings, device names and history stay as they are.

To switch the daily look off, turn off **Check for new versions** in **Settings**. **Check now** still works then. You can always update by hand too: download the newer installer from the [Releases page](https://github.com/JakubTuta/SpiderRed/releases) and run it the same way.

### Removing it

Open Windows **Settings**, then **Apps**, find **SpiderRed** and choose **Uninstall**. This removes the app and the background helper. The uninstaller has a box to delete the information SpiderRed saved (the device names you chose, the list of devices it has seen, and your history). Tick it to remove everything. SpiderRed keeps this information in a folder called `data` inside the folder you installed it in, and nowhere else.

## Questions

**Will it slow down my internet?**
No. It does not sit in the path of your traffic. While **Search my network** is on, it sends a few hundred tiny messages every 5 minutes. You will not notice them. The **Home name server** is the one exception: when it is on, the small "where is this website?" questions of your devices go through this PC. Passing a question on takes a moment, and it is not noticeable. Pages and videos do not go through this PC.

**Is it safe?**
It mostly reads information Windows already has. While **Search my network** is on, it also asks devices at home who they are. It does not break into anything and does not change settings. Its design and its limits are written down in [SECURITY.md](SECURITY.md), which also tells you how to report a problem privately.

**Does SpiderRed connect to the internet?**
Only for one thing, and you can turn it off. Once a day it asks GitHub, where its new versions are published, whether there is one. This is a plain request for a fixed web address. It does not say who you are, which version you use, or anything about your network or devices. GitHub sees, as for any download, that someone at your internet address asked. If you press **Install**, the new installer is downloaded from the same place, and SpiderRed checks that it really comes from the SpiderRed project before it starts it. Everything else SpiderRed shows is read on your own PC and stays there.

**Does installing need administrator permission?**
Yes, once. SpiderRed installs a small background helper, called "SpiderRed" in the Windows list of services. Installing a helper needs administrator permission. After that, you do not need it to use the app.

**How does SpiderRed know the website names?**
When a program wants to open a website, it first asks the internet "where is this name?". SpiderRed sees those questions (only the name and the answer, nothing else) and remembers which address belongs to which name. When the program then connects to that address, SpiderRed shows the name. It is a guess. Several websites can share one address, and some programs ask in a way SpiderRed cannot see, so a name can be wrong or missing. Then it just says "Internet". SpiderRed matches names to addresses for an hour, and only in memory. The History page saves the website name and how much data it used, so you can look back. It never saves the address, and never what was sent or received.

**Why does Activity say the background helper has to be running?**
How fast each program goes is only visible to the background helper. If you see this message, the helper is not running, so SpiderRed shows only the connections. Run the installer again to set it up.

**What is the background helper?**
It starts with Windows and keeps watching your network even when the SpiderRed window is closed. Some details, like how much data each program uses, are only visible to a helper that has extra rights, so the helper is the part that sees them. The window asks the helper for what it shows. The helper only looks, unless a Windows administrator asks it to stop a program on this PC. If it cannot start, SpiderRed still opens and works, but it cannot show those details.

**Who can see what the helper knows?**
Only the SpiderRed window on this PC can ask it. The helper only answers requests from this PC, and every request must carry a secret code that changes each time the helper starts. The saved information is in a folder that only administrators can open.

**I closed the window and now I cannot find SpiderRed.**
It is still running in the system tray, next to the clock. Click the **^** arrow if you do not see its icon, then click the icon. You can also open it from the desktop icon or the Start menu.

**Why does the Devices page show so few devices?**
**Search my network** is on when you first install SpiderRed, so you see all your devices. If you turned it off, SpiderRed only lists devices your PC has talked to recently. Open **Settings** or the **Devices** page and turn it on to find all of them.

**What does Search my network do?**
It asks each address on your home network, one by one, whether a device is there. A device that is awake answers with its hardware address. A search takes a minute or two and repeats every 5 minutes while the switch is on. Then it also asks the devices it found what they are called, and TVs, speakers and printers for their "business card": a small page that says what they are. The messages are tiny, they stay inside your home, and nothing goes to the internet. It is on when you first install SpiderRed, and you can turn it off in **Settings**. It searches only the network where you first used SpiderRed, until you say that another network is yours too.

**Where do the device names come from?**
The devices tell SpiderRed themselves when it asks, the same way they introduce themselves to a phone app or a printer list. If a device does not answer, it stays "Unnamed device" until you name it. A name you type always wins.

**One of my phones shows up twice. What can I do?**
Some phones and laptops use a different hardware address for each network, or change it from time to time, to protect your privacy. SpiderRed then sees two devices. Press **Same device as…** on one of them, pick the other, and SpiderRed combines them. Both addresses are remembered, so the phone stays one device. You cannot undo this yet, so check the two entries first. Entries marked "Private address" are the likely ones.

**When does SpiderRed tell me about a new device?**
When it sees a device it has never seen before. It stays quiet the first time it looks at your network, and the first time you turn on **Search my network**, because everything it finds then was already there. Phones that change their hardware address on purpose can look new each time. That is expected for now. You can turn the messages off in **Settings**.

**What is "Whole home internet use"?**
Your router counts all the data that goes in and out of your home. If it shares that count, SpiderRed asks for it every few seconds and shows how fast the whole household is using the internet, not just this PC. It only asks your own router, and only while **Search my network** is on. Many routers do not share this, and then the Overview page says so. That is normal.

**What do "Made by" and "Looks like a phone" mean?**
Every network chip has a maker's code built in. SpiderRed looks the maker up in the public list kept by the IEEE, the group that hands out those codes. It also looks at the name and the services a device offers. From that it makes a guess, like "Looks like a TV". It can be wrong, and it says "Type unknown" when it cannot tell. Phones with a private address hide their maker on purpose.

**What does the History page show?**
Three things. How much data this PC used and how much your whole home used, hour by hour or day by day. Which programs and websites used the most. And when each device was online. SpiderRed only writes history down while it runs. Times it was not running show as "not measured", not as zero. Whole home numbers need **Search my network** and a router that shares its counts. How much each program used needs the background helper.

**How long does SpiderRed keep history? How do I delete it?**
One month, unless you choose one week, three months or one year under **Keep history for** in **Settings**. Whole days count: one week means the seven days before today, and today itself. Choosing a shorter time deletes the older history right away. **Delete history** in **Settings** removes all of it. Your devices and their names stay. History stays on this PC and is never sent anywhere.

**What exactly is saved in the history?**
For each minute, hour and day: how many bytes were downloaded and uploaded, the names of the programs and websites that used them, and for how long each device was online. For programs SpiderRed does not know, it also saves what the program file says about itself (its description and the name of the company). That text is deleted together with the history. It does not save the addresses of websites, and never what was sent or received. The website names are a good guess, like on the **Activity** page.

**What does the "What is this?" button tell me?**
SpiderRed has a built-in list of common programs and websites. A person wrote the explanations by hand, in plain words. The list is part of the app. It is never downloaded, so nothing leaves your PC. A program is recognised by the name of its file, and another program could use the same name, so the explanation is a good guess, not a promise. For a program that is not on the list, SpiderRed shows what the program's own file says about itself, with the words "describes itself as". A program can write anything there, and SpiderRed has not checked it. If SpiderRed knows nothing about a program or website, there is no button.

**What is "Your week"?**
A summary of the seven whole days before today. Today is not counted until it is over. SpiderRed compares this week with the week before only for the time it was really measuring, so a week with the PC switched off is still compared fairly. If SpiderRed did not watch long enough, it says so instead of guessing. You need history for at least two weeks to see a comparison, so **Keep history for** must not be set to one week.

**When does the weekly summary come?**
Only if you switched on **Send me a weekly summary** in **Settings**. Then it comes once a week, on Monday or on the first day after that when SpiderRed is running, between 9 in the morning and 9 in the evening. It needs the SpiderRed app to be open or in the tray, because Windows shows the note through the app. When you switch it on, the first note comes next week. If SpiderRed watched less than a day of that week, it stays quiet. The same summary is always at the top of the first page.

**What is the Home name server?**
It is an advanced choice in **Settings**, and it is off until you set it up. Before a device opens a website, it asks a "name server" where that website lives. Normally that is your router. When you set up the Home name server, your router tells your devices to ask this PC instead. SpiderRed passes each question on to the name server this PC already uses, and sends the answer back without changing it. It only counts how often each device asked for each name. It never sees what a device does on the website.

**What do I need for the Home name server?**
The installed SpiderRed with its background helper, a home network that Windows calls "private", and a router that lets you change the name server it hands out. Many routers from internet providers do not allow that. **Settings**, then **Set up…**, walks you through the steps and checks that a device asked. This PC has to stay on. If it sleeps or SpiderRed stops, devices use their backup name server, which should be your router. SpiderRed never keeps the PC awake. It tells you when it sleeps soon or runs on a battery.

**Do all my devices show up in Name lookups?**
No. Some phones and browsers send their questions straight to a company, in a locked envelope, and skip this PC. A device that has its own name server set by hand does the same. A device also needs to reconnect to your Wi-Fi before it uses the new setting. The page shows which devices asked and which did not, so you can see for yourself.

**How do I undo the Home name server?**
Turn it off in **Settings**. SpiderRed then closes the way in on this PC and removes the two Windows firewall rules it added. Then change your router back, so it hands out its own name server again. Until you do, your devices use their backup name server, so they keep working. Uninstalling SpiderRed removes the firewall rules as well.

**Can SpiderRed read my router?**
Only if your router lets a program ask it. Most home routers do not, and many that come from an internet provider are locked by the provider. Today SpiderRed knows one make, Halny (also sold as Fibrain). To find out, open **Settings**, find **Read my router** and press **Connect…**. You need the user name and password that the router wants for this. If the router says no, or does not answer, nothing is saved and nothing changes. SpiderRed only reads and never changes your router. It asks only the router that you connected, and only while you are on the network you connected it on. SpiderRed keeps the password locked, so only its background helper can open it, and you can forget it at any time. The router is asked over your home network without a lock, so another device at home could read the login while it travels. Connecting needs the background helper and a Windows administrator. This was written from the maker's public papers and has not been tried on a real Halny yet, so it may not work for you.

**Can I see the welcome again?**
Yes. Open **Help** and press **Show the welcome again**. The welcome shows by itself once for each Windows user.

**What does "Online" mean?**
SpiderRed saw the device on your network in the last 10 minutes.

**Can it see what is on my phone?**
No. It can see that the phone exists and that it is online. It cannot see inside it.

## A few words explained

The **Help** page in the app explains many more words.

- **Router**: the box from your internet provider that connects your home to the internet and gives every device an address.
- **IP address**: a number like `192.168.1.20` that identifies a device on your network, a bit like a house number on a street.
- **MAC address**: a unique number built into a device's network chip, a bit like a serial number. Some phones change it on purpose to protect your privacy. SpiderRed marks those as "private address".

## Credits

The list of makers comes from the IEEE Registration Authority, which publishes it for anyone to use.

## License

Free and open source, under either the MIT or the Apache 2.0 license, whichever you prefer.

---

*Developers: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).*
