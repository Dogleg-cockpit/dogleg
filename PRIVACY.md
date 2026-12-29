# Privacy

Dogleg runs on your PC. It has no account, no cloud service, no advertising and no usage statistics, and nobody who works on it can see your data.

## What it uses

- The readings of the game's telemetry service while you play, such as ship, fuel, shields and speed.
- The game's own log on your PC, for contracts, earnings, deaths, flights and item moves.
- That log can name other players, such as who shot you down. Dogleg says "another player" instead. The name stays in your encrypted incidents, which nobody else gets.
- Your saved key bindings, and the game's name file if you have one.
- The game telemetry passphrase you give it, only to connect to the game on your PC.

## Where it goes

- **Your records** stay in the `.local` folder inside Dogleg. The passphrase, earnings, hangar and incidents are encrypted for your Windows account. The rest is readable by anyone who can use your PC.
- **A daily copy** of the records, and copies of your key bindings when they change, go to a backups folder in your Windows user folder. Records are kept for the last 30 days.
- **Devices you paired** receive the pages over your home network. Nothing is sent to them until you pair them with a code from the PC.
- **Prices** come from the community site UEX. Dogleg downloads its public lists. That site sees your internet address, as every website does, and nothing about you or your play. Set `"prices": {"enabled": false}` in `config.local.json` to turn it off.
- **Updates** come from GitHub. Dogleg looks there when it starts and every six hours, and GitHub sees your internet address and which version asks. Untick **Update by itself** in the menu of its icon to turn that off.
- **Links** to other sites, such as sc-trade.tools, open only when you press them. That one passes on the name of the item you looked at.

Dogleg sends nothing else over the internet.

## Deleting it

Untick **Start with Windows** in the menu of the icon and quit Dogleg. Then delete its folder, the **Dogleg backups** folder in your Windows user folder and the **Dogleg** entry in the Start menu. Nothing is left elsewhere.

## Contact

For questions, support and security problems: dogleg.luckiness158@aleeas.com
