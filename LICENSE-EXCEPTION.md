# Additional permission for the Star Citizen SDK

Dogleg is under the GNU General Public License, version 3, in [LICENSE](LICENSE), with this one addition:

> **Additional permission under GNU GPL version 3 section 7**
>
> If you modify this Program, or any covered work, by linking or combining it with the Star Citizen SDK (or a modified version of that library), containing parts covered by the terms of the Star Citizen Developer Terms and Licence, the licensors of this Program grant you additional permission to convey the resulting work.

## Why it is there

Dogleg talks to the game through the Star Citizen SDK. The SDK has its own license, in [docs/CIG/LICENSE](docs/CIG/LICENSE): it is only for Star Citizen, and only for free, non-commercial tools. The GPL alone would not allow passing on a program that contains such a library.

What that means for you:

- Dogleg's own code is under the GPL. You may use, change and share it, and what you share stays under the GPL.
- The SDK stays under its own terms. A program built with it, this one included, has to be free of charge and only for Star Citizen, and a changed version needs a name of its own.
- What you contribute comes under the same license with the same addition.
