# Contributing

Bug reports and ideas are welcome as [issues](../../issues). For anything private, see [SECURITY.md](SECURITY.md).

## What cannot come in

Dogleg follows the [terms of the Star Citizen SDK](docs/CIG/LICENSE). So it does not get these, unless the game's makers allow them in writing:

- key presses, macros or anything that plays by itself. A control action is one tap by the player, through the SDK.
- reading the game's memory, its network traffic or its screen
- files, tables, models, icons or pictures taken out of the game
- information about other players, or a way to pool or upload anyone's data
- fees, ads, sponsored features or perks for donors

## Changes

1. Open an issue first for anything larger than a fix, so nobody works for nothing.
2. Run `.\scripts\bootstrap.ps1` once, which downloads the tools into this folder, then `.\scripts\build.ps1`. `.\Start.ps1` starts it on the simulator, without the game.
3. Run `cargo test --locked` before you send a pull request, in a window where `. .\scripts\env.ps1` ran.
4. Leave out names of players, long ids and addresses when you add lines of a real `Game.log` to a test.

Versions are put together in another repository. An accepted change goes in there first and arrives here with the next version, with your name in its notes if you like.

What you contribute comes under the [GNU General Public License, version 3](LICENSE), with the [one addition](LICENSE-EXCEPTION.md) for the Star Citizen SDK. Code under a plain GPL from another project cannot come in, because it does not have that addition.
