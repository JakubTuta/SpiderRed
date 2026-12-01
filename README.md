# SpiderRed

**SpiderRed shows you, in plain words, what is happening on your home network.**

> **Early development.** SpiderRed is not ready for everyday use yet. There is no installer. This page describes where the project is heading.

## What is it?

Your home network is everything connected to your Wi-Fi or router: phones, laptops, TVs, game consoles, smart bulbs. Most people have no idea what is on it or what it is doing.

SpiderRed is a Windows app that answers simple questions:

- Which devices are on my network right now?
- Which programs on my PC are using the internet?
- Did a new device just join?

It answers in everyday language, not in technical terms.

## What you will see

- **Your network** at a glance: how this PC is connected, your router, and how many devices are around.
- **Devices**: a list of everything it finds. You can give each one a name you recognise, like "Living room TV". Names are remembered.
- **Activity**: which programs on this PC are talking to the internet or to other devices right now.

Later versions will add: what each device talks to, an alert when a new device joins, history over days and weeks, and the option to pause internet access for a device.

## What it never does

- It never reads your messages, passwords or the pages you visit.
- It never sends your information anywhere. Everything stays on your computer.
- It never needs an account, a subscription or extra hardware.
- It never changes anything on your network in the current versions. It only looks.

## Privacy promise

SpiderRed keeps a small list of devices and which programs connect where. It does not keep the content of anything. There is no tracking, no advertising and no "phone home". You can delete all its data at any time.

## Use it only on your own network

SpiderRed is for networks you own or look after, like your home. Please do not use it on a network that is not yours. If other people live in your home, tell them the app is running. It can show which devices are active, and that can feel personal.

## What you need

- A PC with Windows 10 (version 22H2) or Windows 11.
- That is all.

## How to get it

Not available yet. The first test version will be announced here.

## Questions

**Will it slow down my internet?**
No. It only watches. It does not sit in the path of your traffic.

**Is it safe?**
It only reads information Windows already has. It does not break into anything and does not change settings.

**Why will it sometimes ask for administrator permission?**
Some details, like how much data each program uses, are only visible to a background helper with extra rights. SpiderRed will ask once, and explain why, before it does this.

**Can it see what is on my phone?**
No. It can see that the phone exists and that it is online. It cannot see inside it.

## A few words explained

- **Router**: the box from your internet provider that connects your home to the internet and gives every device an address.
- **IP address**: a number like `192.168.1.20` that identifies a device on your network, a bit like a house number on a street.
- **MAC address**: a unique number built into a device's network chip, a bit like a serial number. Some phones change it on purpose to protect your privacy. SpiderRed marks those as "private address".

## License

Free and open source, under either the MIT or the Apache 2.0 license, whichever you prefer.

---

*Developers: see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).*
