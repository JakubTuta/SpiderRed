# Security

SpiderRed watches a home network and runs a small helper with system rights on your PC. It should be held to a high standard. This page says how to report a problem, how SpiderRed is built to be safe, and where its limits are.

## Reporting a problem

Please report security problems **privately**, not as a public issue.

1. Open <https://github.com/JakubTuta/SpiderRed/security/advisories/new>. This is GitHub's private vulnerability reporting. Only you and the maintainer can see the report.
2. Say what you found, which version you used, and how to repeat it. A short description is enough. Do not send a real network capture or other people's data.
3. You get an answer in the same thread. If the problem is real, the fix is released as a new version first, and the report is made public afterwards, with your name if you want it.

SpiderRed has one maintainer and no company behind it. There is no paid bug bounty. A report about security is read before anything else.

If you cannot use GitHub, open a public issue that says only "I have a security problem, how can I tell you privately?" and leave out the details.

## Which versions get fixes

Only the newest release. SpiderRed looks for a new version once a day and offers it in Settings (ADR-028), so older ones should not stay around. Fixes are not made for older versions.

## What counts

In scope:

- The desktop app, the Windows Service (`spiderred-service.exe`), the installer and the update path.
- Anything that lets another program, another account, a web page or another device on the network read what SpiderRed knows, change its settings, run code through it, or make it write where it should not.
- Anything that lets a false update be installed.

Not in scope:

- Someone who already has administrator rights on the PC. They can do anything there already.
- A program that runs as the same Windows user who uses SpiderRed. It can read the local token and everything the app shows. This is a known limit, see below.
- Weaknesses of the router, the other devices or Windows itself.
- The warning that Windows SmartScreen shows for an unsigned installer. It is known.

## How SpiderRed is built to be safe

Plain words first. The decisions behind them are in [docs/DECISIONS.md](docs/DECISIONS.md).

**It watches. It changes something only when a Windows administrator asks.**
With no rule, nothing blocks or changes network traffic. The one feature that sits in the path of other devices is the home name server (ADR-027). It is off by default and relays each lookup unchanged. If it cannot answer, the device gets an error at once and uses its backup, so it fails open.

**Blocking is opt-in, reversible and fails open.**
A rule can stop a program on this PC (ADR-030, ADR-031). Only a program that runs as a Windows administrator may make, change or undo a rule, or pause blocking: the service finds the sender from the connection itself and reads the groups of its token, and refuses when it cannot tell. The blocks are held by a Windows session that ends with the service, so a crash, a kill or an uninstall never leaves anything blocked. Programs that Windows and SpiderRed need are never blocked. Every rule can be watched first, paused and undone, and two unclean stops in ten minutes make blocking start paused. Matching is by program name, so it is a convenience and not a security boundary: a program renamed to something else escapes a rule. A third-party firewall can override a block.

The same goes for websites (ADR-032) and for the block lists (ADR-033), which three fixed lists of names can fill. They work inside the home name server: a blocked lookup is answered with an address that leads nowhere, and a lookup the filter cannot judge is passed on, so it fails open. Names that Windows, SpiderRed and its lists need are never blocked, and a rule that always allows a name wins over a list. A device that uses another name server, encrypted name lookups or a fixed address is not stopped. This is a convenience for a home, not a way to keep a determined person away from a website.

While a rule or a list is blocking for a device, the home name server also answers "no such name" for three names that browsers use to ask whether a network wants their private lookups kept off: `use-application-dns.net` (Firefox) and `mask.icloud.com` and `mask-h2.icloud.com` (iCloud Private Relay). This makes those lookups visible to SpiderRed on this network only, and it stops when blocking is paused or only watches (ADR-045). It also reads the alias records of an answer and blocks the answer when an alias leads to a blocked name.

**Blocking one device only uses the home name server.**
A rule that blocks the internet of one device (ADR-034) works like a rule for websites: the home name server answers that nothing is there. It never blocks at the router, so a crash of SpiderRed cannot leave a device cut off. It will not block the router or this PC. A device with its own name server, encrypted name lookups, a fixed address or a new private hardware address is not stopped.

**A connected router is only read, and its password is locked.**
SpiderRed can read the list of devices from a router that you connected (ADR-035). It only asks for that one list, never sets anything on the router, and never logs what the router answers, because other pages of a router's interface hold the Wi-Fi password. It sends a request only from the Windows Service, only to the current default gateway, and only while that gateway's hardware address is the one saved when you connected, so the password never goes to another network's router or to a device that pretends to be it. One try per press of **Connect**: a refusal stops all further asking, even after a restart, until you connect again, so the router does not lock the account. The password is write-only: no endpoint returns it and no log has it. It is saved sealed with Windows data protection as the service account, without the machine flag, inside the data folder that only the system and administrators can read, so a copy of the database or the folder is not enough to read it. An administrator of this PC can still open it, because an administrator can run programs as the service account. Only a Windows administrator can connect or forget a router.

The connection check (ADR-041) sends one ICMP echo request every five seconds to the default gateway and to the first IPv4 name server of the adapter that is on the internet, and to nothing else. The request carries 32 zero bytes. A PC set to a public name server therefore sends a ping to that company, which sees this PC's public address, as it already does for every name lookup. The check can be switched off in Settings and then sends nothing.

The speed test (ADR-042) runs only in the desktop app, only when you press **Test my speed**. It asks `speed.cloudflare.com` for files of zeros (`__down`) and sends files of zeros (`__up`), at most 100 MB in each direction, with no cookie, no account and no identifier. Cloudflare sees this PC's public address and the time, as any website does. The servers are not told anything about your network. A refusal ends the test: nothing is asked again by itself. The service and the in-process backend never make this call, and no request to the local API can start it.

**It keeps metadata, not content.**
SpiderRed stores who talked to whom, when and how much. It never stores what was said, and it keeps lookup counts, and how many of them were blocked, without the time of each one. The **Live** page (ADR-043) shows each lookup with its time and each connection with its address, but only from memory: the latest 2,000 lines are never written to disk and are gone when the service restarts or you delete the history. Any user of this PC can read them through the local API, as they can read the lists on **Usage**.

**It stays on your PC.**
The local API listens on `127.0.0.1` only. There is no account, no cloud and no tracking. SpiderRed makes three kinds of call by itself, besides the pings above. The first is made by the app: the daily look for a new version, a plain HTTPS request to this project's GitHub releases that carries no version, no id and nothing about your network (ADR-028). You can turn it off in Settings. The second is made by the background service: the download of a block list that you switched on, a plain HTTPS request to one of three fixed addresses that are part of the program, with no redirects, a time limit and a limit of 16 MB, that carries nothing about you or your network (ADR-033). A list you did not switch on is never downloaded, and no other address can be entered, not even through the local API. The service reads the text strictly, refuses what is not a list, and keeps the last good copy. The third is the speed test described above, made by the app on a click.

**Only the app can talk to its helper.**
Every request needs a random 256-bit token that is new at each start (ADR-019). Web pages are turned away by checks on the `Host` and `Origin` headers. The token is never logged and never put in a web address.

**The helper has few rights.**
The Windows Service runs as the system but keeps only one basic privilege, one that every ordinary program has too (ADR-020). Its program and its data live in the install folder, which you may choose. The installer closes that folder: only the system and administrators can change it, and other accounts can only read and run what is in it. So nobody else can replace the program that runs as the system (ADR-037). The service checks this every time it starts and does not run when the folder is open to others. Its data is in the `data` folder inside, readable by the system and by administrators only. The one file that other users may read is `endpoint.json`, which holds the port and the token.

**It does not trust a folder or a listener it did not make.**
The service creates its data folder with the permissions already set. A folder it finds there is used only when it is a real folder, not a link, and owned by the system or an administrator. A link is removed and replaced, anything else is refused. When an earlier version kept its data in `%ProgramData%`, the installer moves it in once, and only from a folder that the system or an administrator owns. The desktop app sends the token only to the process that is the SpiderRed service (ADR-029).

**Updates are signed.**
A new version is installed only when you press Install, and only when its signature matches the public key inside the app. The app also refuses an installer that is not from this project's GitHub releases. A GitHub account taken over on its own cannot push an update without the signing key (ADR-028).

**The code is checked.**

- Code with `unsafe` exists only in one place (`crates/winnet/src/ffi/`), every block says why it is sound, and every other crate forbids it.
- Errors are handled, never `unwrap` outside tests, and Clippy refuses warnings.
- Every build checks the licenses and the known security advisories of the Rust dependencies (`cargo deny`) and the web dependencies (`bun audit`).
- The GitHub Actions that build releases are pinned to exact commits.
- The programs are built with Control Flow Guard. The service links the C runtime statically, so it starts on a PC that lacks the Visual C++ runtime.

## What SpiderRed does not protect against

- **Programs that run as you.** The token and the app's data can be read by anything that runs under your Windows account. Such a program can already read the same facts through Windows (ADR-019).
- **Other people who sign in to the PC.** `endpoint.json` is readable by every signed-in account, so on a shared PC they can use SpiderRed's local API. On a home PC this is the same household. The data folder itself stays closed to them (ADR-020).
- **A lost update key.** If the private update key were stolen, an attacker who also controls the download could offer a false update. If it were lost, installed copies could not update and a new version would have to be installed by hand (ADR-028).
- **An unsigned installer.** Until a code-signing certificate exists, Windows SmartScreen warns about a first install. Download only from <https://github.com/JakubTuta/SpiderRed/releases>. The update signature is separate from this.
- **Block lists belong to their makers.** SpiderRed downloads them and cannot check what a list contains beyond reading its names. A list can block a website you want. You can watch a list first, always allow a name, or switch the list off. HTTPS protects the road to the host of a list, not the host: if that host served wrong names, the worst that could happen is that websites are blocked, because a list can never block the names SpiderRed and Windows need. Two of the three lists are under the GPL. They are data that your PC downloads, not part of SpiderRed, which does not include or pass on any list.
- **The router login travels in the open.** The router is asked over plain `http` on the home network, with the user name and password in a header that is only encoded, not locked. Another device at home that listens to the network can read it. Connect a router only when you trust everything at home. A connector for a router that offers `https` would pin the certificate it saw when it was connected.
- **A busy local API.** The API has no request time limit and no limit on connections. It listens on `127.0.0.1` only and needs the token, so only a program on this PC that already has the token could use it that way.

## What has not been tried on real hardware

The author tried the service, the blocking, the block lists and the installer on one Windows 11 PC on 2026-12-04, from an administrator shell: program blocks under the service account (also after a connection was already open, and after the service was killed), the crash-loop guard, a standard account being read-only, the three real lists, the name server and its firewall rules, and `bun run smoke:install`. These parts have unit and loopback tests but have not been run end to end on a real home network or on a second PC. Reports from people who try them are welcome:

- The home name server with a real router and real devices. Only `nslookup` from the PC itself was tried.
- The administrator check from the app's real window. It was tried with a plain program that has the same kind of sign-in as the window, not with the window.
- Blocks together with a third-party firewall, and under a second signed-in user.
- Block lists with a real phone that asks this PC for names. The service's own download is tested against a local server and against the real internet, but not on a PC behind a company proxy.
- The router connector (ADR-035) with a real Halny router. It was written from the maker's public papers and tested with a list that has the shape of the documented example. The author's router is managed by an internet provider and answers only name lookups, so the real failure path (the router does not answer) was seen, and the real success path was not. The usual password that the Connect form fills in comes from those papers, and it is not known whether capital letters matter.
- A rule that blocks one device (ADR-034) with a real phone that uses this PC for names. It was tested with a fake network and a loopback name server.
- The installer on a clean PC and the first update from one release to the next. A script (`bun run smoke:install`) and the release workflow do the first part. The update path waits for the first two releases.

## The M6 review

Before the first public release the design was read through for what a second account, a web page or a bad download could do. This is what it found, on 2026-12-03.

| Found | Fixed by |
|---|---|
| The service needed `VCRUNTIME140.dll`, so on a PC without it the service never started. | Static link of the runtime. Checked in the installer test. |
| A folder chosen in the installer, for example on another drive, let every signed-in user change `spiderred-service.exe`, which runs as the system. | The installer closes the install folder, and the service refuses to start from a folder that others can change (ADR-037). Tested with a standard user's token. |
| Another user could create the data folder (or a link in its place) first, and the service, running as the system, would write through it. | The data folder is inside the closed install folder, is made with its permissions in one step, and is checked before use (ADR-029, ADR-037). |
| The desktop app trusted any `endpoint.json`, and sent the token to whatever listened on that port. | The app checks that the listener is the service (ADR-029). |
| An update would have turned off "start with Windows". | The uninstaller step is skipped during an update. |
| A web dependency (`cn`) was not used. | Removed. |
| GitHub Actions were pinned by tag, and the release job holds signing secrets. | Pinned by commit. |

Checked and found sound: the token handling (constant-time compare, never logged), the order of the `Host`, `Origin`, CORS and token checks, the loopback-only listener, the content security policy of the window, the single Tauri command, the limits of the home name server, and the privileges of the service.
