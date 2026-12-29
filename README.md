# Dogleg, an unofficial cockpit for Star Citizen

A second screen for Star Citizen. Dogleg runs on your gaming PC and shows your ship, contracts and earnings on a laptop, tablet or phone on the same home network. Tap a key on the tablet and the ship does it.

It is free, with no ads, accounts or cloud service. Your readings and records stay on your PC.

> This project is unofficial and independent. It is neither endorsed nor supported by Roberts Space Industries or Cloud Imperium Games.

![The cockpit on a laptop](docs/pictures/laptop.png)

All pictures here come from the built-in simulator. Their numbers are made up.

**[Features](#features)** · **[Set up](#set-up)** · **[What it reads](#what-it-reads)** · **[Not in this version](#not-in-this-version)** · **[Updates](#updates)** · **[Questions](#questions-and-privacy)**

## Features

### In the seat

- **Cockpit:** speed, altitude, shields by side, hull, fuel, quantum range, weapons, countermeasures and ship systems, live from the game. On foot it changes to your health, oxygen and surroundings.
- **Controls:** pages of touch keys for flight, combat, navigation, mining, salvage, scanning and on foot. They follow what you are doing, and you can rearrange them for all ships or for one.
- **Alerts:** spoken warnings on the laptop or tablet, and a line of text over the game, for missiles, low shields, hull, fuel, oxygen and failing parts. You set the limits.
- **Pre-flight check:** fuel, hull and countermeasures at a glance when you board, compared with how you left the ship.
- **Status line:** place, shard, your FPS, the server's FPS and ping on every page.

![The controls on a tablet](docs/pictures/tablet.png)

### Jobs and money

- **Contracts:** what you accepted, its steps and what you finished.
- **Mission runs:** a clock on the running contract, with your usual and best time, and rep and aUEC per hour for each kind.
- **Earnings:** what each trip, ship and session brought in after its costs, and a savings goal.
- **Prices:** where goods sell for the most, and what the shops around you sell. Both come from the player community at UEX.
- **Refinery timers** on every screen.

![Mission runs with the clock on a contract](docs/pictures/runs.png)

### Ships and history

- **Hangar:** your ships with flights, jumps, profit, claims, rentals and maintenance.
- **Flight recorder:** replays the instruments of a flight, compares two flights and looks at each landing. It is off until you turn it on, and recordings are deleted after a day.
- **Last session:** money, flights and contracts of the evening on one page.
- **Career:** hours, days, contracts, jumps and ships since your oldest game log, with ribbons and milestones.
- **Incidents:** deaths, ships lost and shot down, jumps cut short and game crashes, with what is known about each.
- **Items:** what you moved, bought and stored, and where.

![A career page with hours, ribbons and milestones](docs/pictures/career.png)

![The recap of the last session](docs/pictures/session.png)

### Your PC and your sticks

- **Performance:** FPS, server FPS and ping by session, game version, ship and place.
- **Bindings:** every binding you changed in the game, by key, mouse, stick and gamepad, with a button to find what an input does. VKB Gladiator EVO sticks are drawn control by control, other sticks are listed.
- **Safety net:** a dated copy of your bindings and settings each time they change, for example after a game update, and what is different.

### Devices

- A laptop, a current tablet or a phone gets the full version. A light version runs on tablets as old as iOS 9.
- Pair a device with a QR code or 8 digits, for control or for display only.

## Set up

You need Windows and Star Citizen Alpha 5.0. Download the newest zip from the [releases](../../releases/latest) and unpack it anywhere except inside the game's folder. Windows may warn about an unknown publisher, because the programs have no paid certificate.

1. In the game, open Options, then Comms, FOIP, VR & Head Tracking, and copy the **Game Telemetry Passphrase**.
2. Double-click **Setup.cmd**. It finds the game, asks who can open the pages and saves the passphrase, encrypted for your Windows account. If Dogleg still has to be built, it does that too, which downloads about 1 GB of tools into this folder.
3. Double-click **Dogleg.exe**. It runs in the system tray, beside the clock, and opens its page the first time. Click the icon to open the page again, to start it with Windows or to quit.
4. To add a tablet, phone or laptop, click the icon and choose **Pair a device...**. Pick CONTROL or DISPLAY ONLY, scan the QR code with its camera and press **Pair display**, or open the address shown there and type the 8 digits under the code. The numbers of the address alone are usually enough: they lead to the full one. If a page keeps loading on another device, click the icon: its menu says when Windows Firewall keeps devices out, and lets them in. The browser warns about the certificate the first time, because Dogleg made it itself. A device paired with the display code is a guest: it shows the cockpit, and nothing of what you own or did. The CONTROL code opens every page. If your PC later gets another network address, Dogleg moves to it by itself and its menu asks you to pair your devices again. Reserve the address in your router to avoid that.

Did the game move, or do you want a tablet after all? Run Setup again. Your records and other settings stay. For the simulator, without the game, run `.\Start.ps1`. To run it in a window that shows what it does, quit the app and run `.\Start.ps1 -Live -Console`. That window prints the pairing codes too.

To use a tablet, your home network has to be set to **Private** in Windows. Never forward the port to the internet.

A second Dogleg on the same PC works when it has a folder, a port and backups of its own. Setup sees to that. Run one at a time.

## What it reads

- **The game's telemetry service**, through the official Star Citizen SDK. It also sends the control actions the SDK lists, one for each tap, from devices you paired for control.
- **Your own Game.log**, read-only, for contracts, earnings, deaths and flight history. The game writes this file for every player. It is not part of the SDK, and its makers have not said whether tools may read it. Dogleg shows what you did, and never the name of another player.
- **Your own saved key bindings**, read-only, for the Bindings page.
- **The game's English name file**, if you installed a language pack, to show item names instead of class names.
- **Its own updates**, looked up on GitHub.
- **UEX community prices**, downloaded over the internet. Set `"prices": {"enabled": false}` in `config.local.json` to turn that off.

Alerts can also show over the game, in a separate window that takes no clicks. Dogleg never reads the game's memory and never sends a key press. It changes a game file only when you run `Restore-Bindings.ps1` to put back a copy of your own bindings.

## Not in this version

These wait for permission from Cloud Imperium Games:

- Pages built on data from the game files: star map, blueprints, crafting, hand-ins, session plan, ship shopping list, cargo space and ore finder.
- Ship models and item pictures made from your installed game. The shield panel shows simple drawings instead: one each for the Aurora Mk II, the Constellation and the Clipper, and a general one for every other ship.
- The game's own default keys on the Bindings page.
- Reading storage lists, refinery orders and rock numbers off the screen.
- Key presses for actions the SDK does not have, such as moving power and shields. The helmet button works, but puts the helmet in your hand and not on your hip.

## Updates

Dogleg looks for a new version when it starts and every six hours. It installs one only if the makers signed it, and only at a quiet moment: not in flight, in a fight or in a quantum jump. Your records and settings stay, and if the new version does not start, the one before it comes back. Untick **Update by itself** in the menu of the icon to turn that off. Then **Check for updates** and **Install update now** do it when you say so. A copy you cloned with git stays as you built it until you tick it.

## Remove it

Untick **Start with Windows** in the menu of the icon and choose **Quit**. Then delete the **Dogleg** entry in the Start menu, this folder and the backups folder Setup named, normally **Dogleg backups** in your Windows user folder.

## License

Copyright (C) 2026 the Dogleg authors. Dogleg is free software under the [GNU General Public License, version 3](LICENSE), with [one addition](LICENSE-EXCEPTION.md) for the Star Citizen SDK. It comes without any warranty.

- The Star Citizen SDK is downloaded during the build and keeps [its own terms](docs/CIG/LICENSE). Because of them, everything built with it has to be free of charge and only for Star Citizen.
- Fonts and the spoken alerts have theirs in `public/licenses`. The build writes those of all libraries to `dist/licenses/third-party.txt`.
- A changed version needs a name of its own and has to say that it is unofficial.

## Questions and privacy

Bugs and ideas go into the [issues](../../issues), see [CONTRIBUTING.md](CONTRIBUTING.md). For anything private write to dogleg.luckiness158@aleeas.com, and for security problems see [SECURITY.md](SECURITY.md). [PRIVACY.md](PRIVACY.md) says what Dogleg uses and where it goes. In short: it stays on your PC.
