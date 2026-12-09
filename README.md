<p align="center"><img src="icon.png" width="128" alt="Sunrise Tweaks icon"></p>

# Sunrise Tweaks

A client-side native mod for [Sunrise](https://github.com/sunrise-org/sunrise), the Minecraft Java 26.3 rewrite in Rust. It collects client tweaks and helper bots in one click menu.

Press **Right Shift** to open the menu. It has one panel per category:
- **Left-click** a module to turn it on or off.
- **Right-click** a module to show its settings.
- Every module's key can be set right there.

## Modules

**Visuals**
- **Light Overlay:** Red: mobs can always spawn here. Yellow: only at night.
- **Fullbright:** See in the dark: everything is lit as with Night Vision, without its icon. Only on your screen; the server sees nothing.
- **No Darkness:** No fog wall from the Darkness effect (Warden). The pulsing dimming stays on this Sunrise build.
- **No Pumpkin:** No blurry view while you wear a carved pumpkin (endermen still leave you alone). Only on your screen.
- **Weather:** Clear weather on your screen: no rain or snow falling, no splashes, no rain sound. The sky still turns grey while it really rains (this Sunrise build doesn't let mods change that). Switches Sunrise's own Weather setting off while on, and back on after.
- **Spheres:** Spheres only you see: around you, or around blocks you pick. Spawn radius, spawners and more.
- **Free Look:** Hold the key to look around freely while you keep walking straight; let go and the view snaps back. Key mode Toggle: one press on, the next off.
- **Zoom:** Hold the key to zoom in like a spyglass; let go and it's off again. Mouse wheel while zooming: closer or wider. The mouse turns slower while zoomed.
- **Freecam:** Fly the camera around while your player stays put. WASD, Space up, Shift down, Sprint faster. The server sees you standing still.

**Combat**
- **Autoclicker:** Clicks for you: left or right, by CPS or at full cooldown.
- **Inventory Tweaks:** Buttons beside inventory and chest windows: Sort, Sort inv, Deposit (what the chest already has), Take all. Auto Refill puts the same item back into a hotbar slot that ran empty.
- **Totem Helper:** Puts a totem from your inventory into your offhand whenever it has none.
- **Auto Log:** Logs you out of the server when your health drops to the set number of hearts.

**Player**
- **Auto Tool:** Switches to the fastest fitting tool while mining.
- **Auto Eat:** Eats the best food when you get hungry (from the inventory it moves to a free hotbar slot). Never golden apples; rotten flesh only when starving.
- **Auto Mend:** Repairs Mending tools and armor with bottles o' enchanting when they run low.
- **Elytra Swap:** On: double-tap Space (or press it once while falling) and you glide at once, ready for rockets. Wearing a chestplate? The elytra goes on in the same moment. Chestplate back on when you land. Key: swap chestplate and elytra.
- **Easy Bridge:** Look down and right-click: the block goes in front of you (like Bedrock).
- **Macros:** Keys that send your own chat messages or commands. Set a text in chat with .macro 1 Hello! (also /commands, or a .command of this mod), then click its row here and press the key. A held key sends once.
- **Fast Use:** Hold right-click and the item in your hand repeats every tick instead of every 4: bottles o' enchanting and blocks, and other items (snowballs, eggs, rockets ...) if you turn them on. Item cooldowns like ender pearls stay.

**Mining**
- **Legit Mine:** Digs a 1x2 tunnel the way you face and mines the chosen ores it passes.
- **Return Home:** Walks (and digs) back to your home waypoint. Chat: .home x y z / .home set / .home
- **Clear Area:** Mines out a selected box, top layer first. Corners: the block you look at (Corner 1/2, or chat .sel 1 / .sel 2)
- **Path Maker:** Turns the mycelium around you into dirt paths with your shovel. Stops before the shovel gets low.

**Farming**
- **Raid Farmer:** Stands still in a raid farm and hits the raiders that fall in reach. Drinks an ominous bottle when no raid is on.
- **Pillar Farmer:** Mines the End's obsidian pillars, one after another. Never looks at endermen, stops at ground level.
- **Highway Builder:** Builds a highway the way you face (8 directions). Any block: hold it and press 'Use held block'. Restocks from shulker boxes and ender chests.
- **Tree Farm:** Fells the chosen trees around where you start it, replants saplings and picks up the drops. Big 2x2 trees: a spiral staircase up the trunk, then the rest. Only grown trees (natural leaves), never wooden builds.
- **Villager Trader:** Trade window buttons: Trade all (the chosen trade as often as you can pay) and Remember. One-click: open a villager that has the remembered trade and it trades it all at once.
- **Trader Bot:** AFK: walks from villager to villager around where you start it and trades the remembered trade. Payment from input chests (or shulker boxes in your inventory), results into output chests (or shulker boxes). Sold-out villagers get 10 minutes to restock.

## Chat commands

Commands start with `.` and are never sent to the server. Type `.help` for all of them. The main ones:

- Settings: `.set <key> <value>`, `.get [part of a key]`
- Bots: `.mine`, `.raid`, `.pillar`, `.highway`, `.trees`, `.trader`, `.stop`
- Return Home: `.home`, `.home set`, `.home x y z`; Clear Area: `.sel 1`, `.sel 2`, `.clear`; Path Maker: `.path`
- Villagers: `.trade`, `.trade forget`, `.trader in` / `.trader out` (the chest you look at), `.trader clear`
- Macros: `.macro <1-10> <text or /command>`, `.macro <1-10> clear`, `.macro list`
- Other: `.mend`, `.sphere add|here|remove|clear|list`, `.freecam`

## Playing on servers

Every module and bot acts only through the game's normal keys, mouse and aiming, so the server sees an ordinary player. Even so, many servers forbid automation (autoclickers, mining and farming bots, fast use) or run an anti-cheat that flags it. Check a server's rules before you use them there, and don't leave a bot running unattended. Macros send real chat messages and commands.

## Files

Everything stays in `sunrise-mod-data/sunrise_tweaks/` in the game folder, and the mod contacts no other hosts:

- `settings.txt`: all settings.
- `commands.txt`: optional. Chat commands put here, one per line, run about once a second while you're in a world; the file is deleted after.
- `stuck.log`: what Path Maker and the mining bots saw when they got stuck, for finding bugs.

## Install

1. Download `sunrise_tweaks.smod` from the [Releases](../../releases) page, or install Sunrise Tweaks from the launcher's mod browser.
2. Put it in your Sunrise game folder under `sunrise-native-mods/`. On Linux that is `~/.local/share/sunrise/game/sunrise-native-mods/`.
3. Start Sunrise and enable the mod in the mod menu.

The key for the click menu can be changed in *Options → Controls* or on the mod's Config page.

## Build from source

You need Rust and the Sunrise mod tool (`cargo sunrise-mod`).

```sh
cargo sunrise-mod check
cargo test
cargo sunrise-mod build
```

The packaged mod ends up in `target/sunrise-mod/sunrise_tweaks.smod`. Fullbright and No Pumpkin change game code through Sunrise's native mixins (see `sunrise-mod.toml`), so the mod is pinned to the Sunrise build named there.

## License

[MIT](LICENSE)
