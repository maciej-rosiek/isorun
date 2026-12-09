# What's new

Notable changes to Isorun, newest first.

## Unreleased

- On the web, offline games show the redrawn sprites too (they were left out).
- The redrawn sprites in games online too: the first game fetches them once (about 34 MB) while you play, and they swap in when ready; F9 or the button in the top-left corner swaps them for crawl's own.

## 0.1.7 — 2026-12-09

- The sprites are redrawn at twice the detail, every monster, item, wall and floor, in offline games (stable and trunk): F9 or the button in the top-left corner swaps them for crawl's own to compare.
- Morgues: every account (Accounts › morgues) lists the games it has finished, on a server or on this device, with the score, the character, how and where it ended; sort them by date or by score for your high scores, and open any morgue to read it, its columns lined up. An offline game's morgue reads from the end screen too.
- X and Y open on Spells and Gear again once you move, and where you left them while you stand still.
- While you aim Airstrike, the open cells round the target show green instead of vanishing.
- Bookcases, torches and windows no longer lend their look to the stone of door frames and stair pits: the level's commonest masonry does.
- Hold RB to reach with a polearm (crawl's v): the pad shows Reach beside Fire whenever a reach weapon has a target, and the aim says Reach or Hit where it said Fire.
- Gear that changes your spell failure (and, on trunk, a skill) has a Description | Spell failure switch on its description, so a pad or touch player can see the rates too.
- Gozag's Potion Petition and Call Merchant, Nemelex's Draw Three and the choice of your ancestor's gender list their choices on the prompt card, so a pad or touch player can answer them; the petition no longer gets stuck.
- The server list is the official one, with where each server is: CBR2 on its new port, CRG, CBRG, CNC and CPO added, CKO and CWZ gone.
- A pad Chrome on Android has no mapping for (an AYN Thor's) works with its buttons where they belong.
- A vault wall dressed in feature art, like the Bailey keeps' Beogh banners, stands as a wall instead of lying on the floor.
- Gates and double doors stay doors while you aim a spell through them, and a broken door counts as an open one.
- The quiver no longer shows a spell's fail rate.
- The default look keeps the tiles' own pixels (Upscale: pixel) with shallower shading depth and a thin dark outline around shapes, and the edges of monsters and items stay smooth however near the camera comes, instead of stepping along the pixel grid.
- Changing how the tiles are painted (the Look settings) no longer garbles the characters and items in view until a reload.
- A new look: the windows, the dock, the menus and character creation are pixel art in a darker key, iron frames over brick with skull nameplates, stone buttons, bone key caps, brass for what is selected and oxblood for the one thing to do now; the text is in a pixel font, and Settings › Interface › Pixel font makes it blockier still.
- The level-up banner, the classic HUD, the Find screen, the inspect card, the touch bar, the tap menu and the on-screen keyboard take the new look too: iron frames, stone buttons and pixel coins in place of glows and gradients.
- Text is easier to read over the stone: quieter bricks behind it, a dark shadow under it, brighter dim text, and a new Settings › Interface › Text size (larger by default) on top of the UI scale.
- Good items on the floor no longer stand in a column of light that hid them: they glow softly on the floor and a thin band of their colour traces their outline, orange for a random artefact, gold for a named one.
- Once crawl says the level is explored, the dock's main action becomes the way down: travel to the stairs down, in Explore's place, until a door opens onto new ground or a new item turns up.
- At low health the edges of the view swell red with each blow that leaves you under a third of your hit points, then fade: crawl's red warning flash, which the isometric view did not show.
- Fights show what a blow was made of: a flaming brand throws fire sparks and a warm flash, frost falls in pale crystals, lightning darts, poison and acid drip, draining and magic drift up in violet; the damage number takes the colour, and the sound of the element rings under the blow.
- A shield block shows: gold sparks fly back at the attacker, "block" floats up, and a knock sounds, where it used to read as a hit, or as nothing.
- Spells you see land show on whoever they touch: green motes rise for a heal, gold for haste or might, violet ones sink for a slow, sleep or confusion, and a blink bursts in pale blue.
- In a fight against several monsters of one name, the right one swings and the right one falls: the blows of a pack go round those beside you, yours go to the one you attacked, and a monster that left the map just before its death message still falls where it stood.
- A flaming or freezing weapon no longer swings twice on one blow, and "You block the orc's attack" no longer shows as your hit on the orc; a message crawl folds into "x3" plays three times.
- The web page plays stable or trunk offline: Offline versions downloads each to your device when you ask, and a downloaded version stays as it is, your saves with it, until you take its update.
- The Linux and Windows apps play trunk offline too: Offline versions downloads it when you ask, offers an update when a newer trunk (or stable) is out, and your saved game carries over to it.
- A white exclamation mark over your character while the messages wait on --more--, so an explore that stopped shows why at a glance.
- The web page works with no connection: once you download a version of the game to your device, it opens and plays offline with no internet. Its row says "ready offline" once it is saved, and how far it is until then.
- Play offline on the home screen, beside the server's games and Watch: a game on this device with no account switch, and the character waiting in it ("Continue DCSS 0.34 · a level 3 Minotaur Berserker").
- The web page starts again in browsers without WebGPU (Firefox, Safari): the travel exclusion marks and the actors' shadows stopped it there.
- The web page on Linux draws with WebGL2: in Chrome without its Vulkan flag, WebGPU showed the page cut into shuffled blocks. `?webgpu` in the address brings WebGPU back.
- Share the log (the home screen's utilities, and the Isorun menu in a game): what the app wrote down, to send with a report of a problem. On Android it goes to the share sheet, elsewhere to the clipboard. On Android the log also notes when the app is held up, and where, so a "not responding" can be traced.
- A blow on an invisible monster ("You hit something.") shows and sounds: you swing, the hit lands on the cell you struck at with its sparks, its sound and its damage number; a blow from one ("Something hits you.") hurts you on the screen too.
- Aiming with the arrow keys and stepping with Space no longer opens a quick slot or a screen now and then: Tab (autofight) no longer puts the keyboard on the HUD's buttons.
- Android: no more "Isorun isn't responding" after the phone is locked and unlocked: the game waits for the lock screen to go before it draws again.
- Android: the sound comes back after the phone is locked or the app left: it pauses while the game is away and starts afresh when it returns.
- You, the monsters, the items and the fountains and plants look less flat: each part of a sprite (a head, an arm, a belly) is rounded and catches the light on its own, and everything that moves casts a soft shadow on the floor, away from the nearest wall torch. Tune the look's new Sprites section sets the relief, the form light and the shadows, or turns them off.
- Tune the look switches Sight light on and off at its top, so you can compare while you tune.
- A Sight light setting (Graphics, off by default): you carry a light whose shadows are exactly what you can see, and what you only remember, water and lava too, is drawn as a cool blue map.
- A Frame rate setting (Graphics): the app draws at most 60 frames a second by default, which saves a phone's battery and keeps it cool; 30, 90, 120, 144 or Unlimited are there too.
- A new look, Two-tone: a warm light from the left and a cool one from the right of the screen, so every wall shows at a glance which way it faces, whichever way you turn the view.
- A new look, Ink: the dungeon in grey ink on paper, and only what matters in colour: you, the monsters, the items, doors, stairs, altars and the like.
- A travel-excluded area shows on the dungeon floor again: crawl's red cross on each excluded cell, as the minimap has it.
- The inventory shows the right card when a weapon or armour and a scroll or potion share a letter (crawl now lets them); pointing at one no longer lights up both.
- Loot as in Diablo: an item a monster drops as it dies flies up out of it, turns over and lands on the floor with a clink.
- The dungeon has no sun any more: an even light and crawl's torch walls light it, so a narrow corridor is no darker than a room and the torches are the bright places; each frame does less work. The looks' Sun and Shadows settings are gone.
- The torches are crawl's own: the torch walls some vaults have light their rooms with a warm light, and a wall by a torch, or by several, no longer glares white. The torches Isorun added to the walls, and the sparks around them, are gone.
- The parts of a level above or left of where you came in are no longer drawn as if in sight with no torch light: what you only remember is darker there too, and the torch walls light them.
- Good items on the floor stand in a slim column of light with a soft glow around them: orange for a random artefact (legendary), gold for a named artefact (unique); a dropped one chimes when it lands.

## 0.1.6 — 2026-10-22

- Find (Ctrl-F, the dock's Find) is a screen to browse: everything you have seen, on every level, in categories (weapons, armour, potions, scrolls, wands, jewellery, stairs, altars, shops, portals and more) with counts, your level first and new things on top; a tap travels there, a long press shows the details, and the search box still asks crawl.
- Offline games no longer freeze the app (and Android no longer says it is not responding) when you tap or press keys faster than crawl answers, as in a fight at low health; your keys wait for crawl instead of the screen.
- On a phone crawl's text prompts (Find with Ctrl-F, inscribe, naming, a menu's filter) bring up the phone's keyboard, in the app and in the browser; the field stands at the top where the keyboard cannot cover it, with Cancel and OK buttons, and a tap on it brings the keyboard back.
- On a touch screen an item's card (and the dock's, the action panel's and the cell's) shows only while your finger rests on it and goes when you lift it; a tap opens the item's actions with no card left over the backpack.
- In a phone's browser a tap on the dungeon walks there again, and the Settings over the game take taps (a finger that moved a little chose nothing); a tap beside them goes back.
- On a phone, menus where you choose several things (pick up, drop) have an Accept button that takes what you chose, gold and with the count ("Accept (2)"), and Select all where crawl has it; a tap on the bar's buttons no longer closes the menu. On a pad, Start accepts.
- Every screen that scrolls shows a thin gold scroll bar, on a phone too: the title screen, accounts, servers, Watch, What's new, About, the rc file, character creation and crawl's menus.
- A Minimap setting (Settings, Interface): Auto hides the minimap on a phone, where it covered the view, and shows it on a bigger screen; On and Off always do. The level map (X) is there either way.
- The minimap is smaller on a mid-size window (about 250 points on 1024x768, where it was 380).

## 0.1.5 — 2026-10-16

- Starwater shows a night sky: dark blue water with drifting violet and stars that twinkle and glow.
- Mud from a liquefying spell is thick wet brown mud, the floor of the Slime Pits shines under a film of slime, and corroding ground bubbles yellow-green; the cell card says mud and corroding ground.

## 0.1.4 — 2026-10-16

- Lava looks like lava: dark plates of crust on molten rock that flows and glows, with a red light on the floor around it. It was drawn as water.
- Swamp water is murky and green, the toxic bog bright green, and shallow water lighter than deep water, so you see where you can wade.
- The card about a cell names its liquid: deep water, shallow water, toxic bog or lava.

## 0.1.3 — 2026-10-16

- LT held to explore (Settings, Controls, LT explore: Hold) stops the walk when you let go, in a game on this device too: the offline game read the stop only once the walk was over.
- The card about the cell under the cursor says nothing about a wall, where it showed the wall's tile name ("Brick dark 1").

## 0.1.2 — 2026-10-16

- The desktop app starts from Steam on Linux: Steam's overlay crashed it at launch.

## 0.1.1 — 2026-10-16

- The desktop app's AppImage starts on a Linux with no libfuse2, such as CachyOS on a ROG Ally.

## 0.1.0 — 2026-10-15

- The dock: health and magic orbs, ten quick slots for spells, abilities and consumables, the experience bar, the actions the square offers and a button for every screen, so everything is a click or a pad press away; the inventory has a paper doll, and the character sheet every number. Settings, Interface, HUD switches back to the classic panes.
- Levelling up: a LEVEL banner with the hit points, magic and attributes it brought, and the attribute choice of every third level as three cards on the same screen, for the mouse, the keys and the pad.
- The game drawn isometrically: the DCSS tiles in 3D, upscaled, with lights, shadows, fog of war, water, doors and stairs; the camera turns, tilts and zooms; directions follow the screen; fights show blows, hits and deaths.
- Sound: steps, blows, hits and deaths, doors, stairs, pickups, gold, spells, potions, scrolls, menus, a heartbeat at low health, the drip of the dungeon, water and lava near you, and music by place; the Audio settings set the volumes and mute.
