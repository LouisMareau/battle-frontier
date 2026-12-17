# The game

What the player sees and uses: the main menu, the Options, controllers, the overworld, the HUD and what is not done yet. Moved from the README, text unchanged.

## Main menu and Options

The game opens on its main menu, over the world: the map new games start on, its creatures
and people about, the camera drifting slowly over it, lit at the time it is where you are.
**Continue** (the saved story, where you left it), **New game** (asked first when it would
replace a saved story), **Options** and **Exit** (in the browser, a tab the page may not close
says so), in white Roboto: an item hovered grows a little and steps right; one picked steps
right while the others slide left and fade (every tween 0.3 s at most). The **Options** are in
tabs, each in categories that a click on their name closes and opens (a closed one is a
single row for the game's buttons, A opening it): **Game** (Battles: text speed, timing
windows and rings; World: the time of day), **Graphics** (Quality: resolution, shadows, indirect light, **Particles**: Few, Normal or Many, how many sparks, embers and motes the effects make and how many of them light what's round them;
Post-processing: **Pixelation**, the world in big square pixels in 15-bit colour, its **Pixel
density** from 0, the fewest (about as many as the GBC's 160 by 144 screen had, with the
camera 16 cells off), to 1, the screen's own (none), the pixels bigger as the camera comes
closer and smaller as it pulls back, so what's further off keeps its shape (the overworld's
camera stands back further than that, so its pixels are smaller there); **LCD screen**, the colours as the GBA's or the
GBC's screen showed them, with the thin gaps between its pixels when the pixelation is on:
the colour transforms of the Pipit emulator, "gba-color" for the GBA, Gambatte's for the GBC;
the editor keeps the screen's own look), **Controls** (Buttons and D-pad: what each button
answers to on the device in use: the keyboard's keys, or a controller's buttons while one
is in use; one clicked, or A on it, takes the next one pressed, "+" adds one; while one
waits, Delete or the controller's Select takes it off, Esc or its Start keeps it; a
right-click takes one off too) and **Audio** (Volume: master, effects, ambience); they're kept between runs, in the browser's storage or
`build/save/options.json`. The mouse works the menus, and so does a controller (or the
keyboard), all of them, with nothing left for the mouse: in the Options, L and R go through
the tabs, the d-pad through the rows and their values (a ring round what it's on), A presses.
The Editor's icon is the one exception: the editor is made for a mouse.

## Controllers

**Controllers** work everywhere the game reads its buttons (the menus, the Options, the
overworld, the battles), read by [gilrs](https://gitlab.com/gilrs-project/gilrs): the
system's own way on the desktop (Windows.Gaming.Input on Windows), the Gamepad API in the
browser, where a controller shows once one of its buttons is pressed. As they come: A is the
lower face button (A, Cross), B the right one (B, Circle; held walking, it runs, as Shift
does on the keyboard), the d-pad or the left stick moves,
LB and RB are L and R, Start (Menu, Options, Plus) puts the ring on the overworld's buttons as
Esc does. The game
listens to one device at a time: a controller connected (or there at the start) takes over,
and whichever device is used while the game's window is active takes over from the one
before (a key, a click or the mouse moved for the keyboard; a button or the stick for a
controller; nothing counts while the window isn't the one in use). A controller come or gone
says so at the foot of the screen; with one in use, the mouse pointer hides, and the hints
name its buttons as printed on it (A, B, X, Y; Cross, Circle, Square, Triangle; or A on the
right and B at the bottom, told by its maker's USB number).

## Time of day, the Editor icon and the look

The time of day is the real one, where you are, hour by hour: the sun crosses the sky, dawn
and dusk colour it, the lamps come on at dusk. The **Editor**'s icon (a white pencil, bottom right) opens the tools
the game is made with; the first time in a run it says what they are and how what you make
gets into the game: a pull request (see `CONTRIBUTING.md`), until you tick "Don't show this
again". The game's icons are SVG (`crates/game/icons/`); its text is Roboto (Light, Medium
for headings, Bold for titles).

## The overworld

- **The overworld** (the main menu's New game or Continue, or `--explore [ID]`) is the game
  itself: the map walked full screen with its actors, events, sounds, lamps and animated
  props, no editing (the same code as the editor's Walk, without its panels:
  `MapEditor::play_ui`). Its camera stands back, 28 cells off and looking down at 58°, over
  real-size trees (the wheel takes it from 10 to 60), and what stands between it and the
  walker (trees, props) is seen through round them, dithered away more the nearer the middle of
  a cone from the camera to them, so they never go out of sight in a wood (the editor's Walk
  too). A new game starts where the world settings say (`start`: a map, a
  cell and a facing, one for the whole world). The editor's map panel (nothing selected),
  under New game, sets it: "Pick it on the map", then click the cell (or drag from it the
  way the player faces; Esc stops), or "Start new games here" (where the walker stands or
  the view looks); "Facing" turns it a quarter, "Go to it" opens its map on it. Set on any
  map it moves there; it's marked on its map (a ring, an arrow the way the player faces)
  and in the World view. The story is kept between runs, one slot: the map, where
  you stood and which way you faced, and the flags (the browser's storage;
  `build/save/story.json` on the desktop), saved as they change. Warps, seams and a script's
  battle work there (the battle plays, then it's back to the map).
- **The hero** is the player character, on the overworld and in the editor's Walk mode (the main menu's backdrop has no walker). It is one fixed character, id `hero`, named "Hero": a chibi two and a half heads tall, in a sombre look (dark amber hair, a dark rust jacket and trousers, a charcoal scarf, goggles with amber lenses, a satchel for the Bag) with nothing that glows. The model is temporary: what lasts is its skeleton and animations, which a final character skinned to the same bones will play unchanged (how it is made: [blender.md](blender.md)). The old stand-in made of shapes only fills in when the hero's record or model is missing. The player can't choose anything about the hero yet; a character creator on New game is planned.
- **The hero's animations** follow what the player does, fading from one to the next in about a tenth of a second. `idle` when standing; `walk` or `run` (Shift or B held) by the distance covered, one stride a cell; `jump_forward` over a jump and `drop` down a ledge, each over the move's own time, then `land` or `land_hard`, which the next step cuts short (none when walking straight on); `swim` at the surface and `swim_under` below it. `pickup` plays when a container that still holds something is opened, and the A button waits until it ends. `kick`, `throw`, `crouch` and `jump` are in the model but nothing triggers them yet: a script's timeline can play them on the map. A clip the model lacks plays its `idle`. The clip names, lengths and the check are in the Animation bullet of [maps.md](maps.md) and in [development.md](development.md).

## The HUD

- **The HUD** over the overworld (`play_hud.rs`): the map's name and the keys top left, and
  its buttons in layout groups (`layout.rs`: rows anchored to a corner of the screen that
  place their buttons themselves, one after another, so a new button is one more line in its
  group; each button frosted glass, the world behind it blurred, a white icon on it):
  **Team** bottom left (where the game's menus go), **Settings** (the Options) and **Exit**
  (back to the main menu, the story kept) top right. Esc no longer leaves: it (or a
  controller's Start) puts a ring on the buttons, the arrows or the d-pad move it from one to
  the next (across the groups too), A presses, B goes back; the world waits meanwhile.
  **Team** opens its list beside it: the five creatures that fought in the most of your last
  ten battles (the more recently, the sooner), your **main** first, pinned with a click on it
  (there's always one: the team's first in a new game; it's the one sent out first in a
  battle, the others after it in the team's order), then **View all**. The list closes with
  Team again, a click anywhere else (the other buttons too) or View all. The story keeps who
  fought in each battle and the main (`team.rs`).
  **Bag** (by the Team) opens what you carry (`bag.rs`, `bag_ui.rs`; kept in the story): the
  pockets inside the bag as tabs, Consumables, Items and Key items, each a grid of cells
  (`settings/world.json`'s `bag`: how many across and down) its items lie in, each taking
  its own (an item record's `size`, cells across and down; nothing stacks in a grid: two
  potions take two cells), and on the bag's side, to hand whatever the tab, the **IDPs' dispenser** (a
  tube a kind of IDP, as many as a tube holds) and the **tool rack** (a tool a hook: a
  scooter, say). Drag an item to move it within its pocket: the cells it would take show
  as it goes, lit where it fits, crimson where it doesn't, and a right click (or R) turns it a
  quarter; the game's buttons do it too (the arrows move a cursor over the cells, tubes and
  hooks, A takes up and puts down, L or R turns, B puts back or closes; L and R change the
  tab). The usual few of each come with a new story. Items are found in the world in
  **containers**: a prop of the `container` category placed with one item in it (Select it: **Holds**; a container always holds one, a gatherable item or one with no source, never one creatures drop: [maps.md](maps.md), **Containers and gatherable items**). The game's container is the **item ball**, a red and white ball in the way until it's taken; Route 1 has three, holding a Potion, an IDP and a Reinforced IDP. Picked up on foot with A in front of it, once (the save's flag `took:MAP:X:Z`): the item goes in the Bag, the line says what was found ("Found Potion!") and a short two-note sound plays; then the container is drawn as its **emptied** look when its record names one (an open chest, the rubble scattered; the item ball's is nothing at all, so the ball is gone and walked through), and A on it again says "Nothing more in it.". With no room left in the pocket the line says so instead, nothing plays, and the item waits in the container for another visit. A taken container stays taken after a save and a load. Items are also given by the story (a script's `give item`). A **bigger bag** is an item too
  (its record's `grows`: which pockets, to how many cells): found or given, it grows those
  pockets instead of going in one (`bag.rooms`, kept in the save). In a battle the Items menu offers what
  the Bag holds that a battle knows (`battle_use`), the IDPs only from there, and what's used
  comes out of the Bag after. An **IDP** (an inter-dimensional pocket) thrown at a wild
  creature unfolds into a net that takes the creature into it; the pocket's seams then light
  up as the creature strains (the harder, the nearer it came to breaking out), and go dark as
  it gives up (caught) or flare and burst as it forces its way out, the creature back where it
  was: no tilts.
  **After a win**, every foe knocked out is rolled for its drops (`drops.rs`; a creature's `drops`, [content.md](content.md)): wild, trainer and gym creatures alike. A creature you caught drops nothing, and a battle you lose or flee drops nothing. The results screen lists them under **Drops**, one line an item with its count, and what dropped is already in the Bag. When a pocket has no room for one, a prompt says "No room in" that pocket and offers the things you could throw away to make room (only those whose removal makes room; a dispenser tube goes with everything in it, and says how many): Up and Down pick, A swaps, B throws the new item away instead, and clicking works too. A line says what was thrown away. **Fight again** and **Back** wait, with their A and B keys, until every prompt is settled; the press that settles the last one does not also leave the screen. A Test battle from the editor has no Bag, so its drops are shown marked "not kept". Items found in the world are the **containers** above: a gatherable item (its `source` is `gather`) never drops, and a drop is never put in a container.
  **View all** is a board of cards on frosted glass, every creature, five a row: the list's
  five first (the main, then who fought most), then the others; sorted another way (the Sort
  dropdown: most used, level, name, HP or number; Reversed, the other way round) or only some
  types shown (the Types dropdown: a checkbox each, as many at once as you like, All and None
  at its top over a line; the two fields in one box), the main stays first. Each card has the
  creature's picture (its pixels doubled), its name (its own, if a party gives it one: a
  member's `name`, 16 letters at most; battles call it so too) and level, its number (and its
  kind's name under a name of its own), its types, its status (or KO, or LOST), HP, MP and
  Exp in bars, and its kind's base stats. Out of battle every creature is whole for now (each
  battle starts it so, and none of that is kept after) and sits where its level's Exp begins
  (its growth rate's: Exp isn't earned yet). Hovered, a card shows its pin (grey; the main's
  is always there, white): pressed, that one is the main. A card clicked opens its details:
  the cards turn into thumbnails (the picture, the level, the main's pin), three a row down
  the left, one clicked showing its own, and the creature fills the right: its picture (three
  times its pixels; its model, idle, once creatures have models), what its card has, its
  lifeforce (a bar, with its number), a button to pin it, and its moves, a tab each, the one open with its type, kind,
  power, accuracy, MP, what it does and its five levels (those reached lit, the one it's at
  marked, the XP for the next). With the game's buttons the arrows or the d-pad go over the
  cards (or the thumbnails and the details' buttons) and the controls above them (and an open
  dropdown's choices), A presses, L and R go through the sorts, B closes a dropdown, then the
  details, then the board; the info icon by Close (the cross, top right) says so.
  **Lifeforce** is a gauge, 0 to the world's top (`settings/world.json`'s `lifeforce`, 100
  unless it says otherwise): a creature knocked out in a story's battle loses its level's
  worth (a level 15 one, 15), up to the world's cap (`lifeforce_ko_cap`, 20: from level 20
  on, 20 a knock-out); with none left it's lost for good (greyed, LOST): it isn't sent into battle and can't be the main, and only a very
  rare consumable (to come) could bring it back. Ways to get some back (resting at an inn)
  are to come too. With none of the team left to fight, a battle doesn't happen. The story
  keeps each one's lifeforce with the team, a plain number.

## Not yet

- The content browser only reads; the map editor saves maps (other records next).
- Maps: creatures roam but don't battle yet (walking into one does nothing; a script's
  `battle` does), actors and events don't know a building's floors yet; on stairs along a
  ramp the walker follows the ramp's slope, not each step; most props are still stand-in
  shapes (samples made in Blender: `stone_well`, `flag_pole`).
- Items are content records (`data/items/`: each with its pocket, its cost, its cells in the Bag and its
  stack, and whether it is dropped or gathered), but what a battle does with one is still the `core` crate's fixed list, matched by
  the record's `battle_use`.
- The overworld (Explore) has no doors into interiors as separate maps: buildings are
  walked into in place; between levels outside, ramps only (no stairs); the save is one slot.
- Sprites are battle pictures on billboards. The renderer can take 3D models later
  (glTF), the battle code doesn't care.
- No touch controls yet (keyboard, mouse and controllers); no music. Controllers don't
  rumble.
