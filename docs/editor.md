# The editor

The map editor and its windows: the top bar and panels, each tool, auto-save, the asset browser, Publish, Review, the Claude sign-in, model requests and Builds. Moved from the README, text unchanged. What a map is made of is in [maps.md](maps.md).

## The top bar, panels and layout

The editor (the main menu's Editor, or `--maps`) opens on the map it last had, else the one
games start on. Its top bar has its buttons in groups by kind, each in a border of its own
(where it is: Maps and Menu; which map; Save, Auto-save, Undo and Redo; Sign in and Publish;
Claude sign-in; how it shows: the time, Lamps, Sounds, Animate, Water, Grid, Fit;
Creatures, Debug and Walk; the panels' toggles at its right end), a whole group going on to
the next row when one doesn't fit. Its
**Menu** goes back to the main menu, to the **Content** (every
record, both spaces) and to the **Test battles** (every encounter by region, to try it, with
the party at its level or the AI on your side; a battle goes back to them), and shows the
welcome again ("About the editor"). The tools and the level (-20 to the world's `max_level`, 60 in the game's world, and never above 61, the highest level a row can write; PageUp/PageDown or +/- step one level and stop at either end; 0 is sea level, levels below it
are blue) are
at the top of the **Toolbox** (on the left), the tool's settings under them. The level is one
field on one line, left to right: a slider for the levels below 0, a down arrow, the level
(click it to go back to 0), an up arrow, a slider for the levels above 0, then the red
**Abyss** choice. The slider on the side the level isn't on rests greyed at -1 or +1. The **Inspector**
(on the right) shows what's selected (a prop, a building), or the map itself (name, size,
what's on it), its rows as wide as it is; the bar at the bottom shows the cell under the
pointer and the last message. Every panel but the top bar and that bottom bar docks (on the
left, on the right or along the bottom) or floats in a window of its own, and goes from one to
the other at any time: drag a docked one by its header (its grip and name) and let it go on a
side of the view to dock it there (targets come up on the view's three sides as you drag, the
one under the pointer lit and where the panel would go shaded; the panels already docked on a
side count as that side; the dropped one goes innermost, by the view), or anywhere else to
float it where it's dropped; drag a window by its title bar onto a side to dock it the same
way; or its header's float button, a window's dock button (it docks on the side it's nearest);
drag a docked one's edge to size it. The Toolbox, the Inspector and the Assets
come docked, the rest closed (the Requests, the Post-processing, the Abilities, the Builds and the JSON in windows).
Each has its toggle at the top bar's right end (Toolbox, Inspector, Assets, World, Timeline, Requests, Post-processing, Abilities, Builds, JSON), its icon and name (the chevron before them folds
the names away, leaving the icons); right-clicking one pings its panel, opening it if it's
closed: shaken a moment, rings round it (coming in from a docked one's edges, going out round a
window). The layout is kept as it was left, after a restart or a reload (the browser's storage,
or `build/save/` on the desktop).

## Water: seeing the floor under the sea

The sea hides what lies under it: past about 5 levels down the water's shading leaves no floor to see. The **Water** choice in the top bar's view group (between Animate and Grid) lets you see and work on the ocean floor. It has four modes:

| Mode | The water is |
|---|---|
| **Auto** (the default) | thinned to a faint tint while you work under it, normal otherwise |
| **Normal** | drawn as the game draws it, at every level |
| **See-through** | always thinned to a faint tint (a fifth of its strength) |
| **Hidden** | not drawn at all: the floor, the shore and your marks show as on dry land |

**Auto** thins the water when the editor is not on foot and any of these holds:

- the level is below 0;
- the Ground tool is on and its brush paints the Abyss or a water terrain;
- the Zones tool has an underwater pool picked.

Otherwise, and always on foot (Walk), Auto leaves the water normal. Normal, See-through and Hidden are fixed: they hold at any level and on foot, so they override Auto.

A change fades in over about a third of a second instead of popping. With the water thinned or hidden, the shore's wet band and swash draw as their own terrain (sand on a beach), and a shallow cell is see-through like a deep one. The pointer already picks the floor cell under the water, so painting, digging, placing, selecting, undo and redo work the same as on land; the tools' marks and selection outlines show through the water, and in Hidden at full strength. The choice is kept between runs (the browser's storage, or `build/save/` on the desktop) and is not written into the map. There is no hotkey.

With the water thinned or hidden, what was under it reads as ground and void instead of sea: the cliff faces of water cells are drawn as rock in the seabed's sandy tone instead of their terrain's blue, and the Abyss (its walls and the top closing it far down) is a dark void. Both fade in with the water, fully by See-through; in Normal and in the game nothing changes.

One limit: the Dig tool still refuses water floors ("water can't be dug"), which limits digging under the sea (card E-373).

## Ground

**Ground** paints terrain and, with "set the level", raises or lowers cells to it: the cells
under the pointer as they stand, whatever the level picked, outlined where they'll go (a
stroke goes by the ground as it was when it began, not as it has raised or sunk it);
right-click picks a cell's terrain and level. **The ocean floor** is painted the same way:
pick a terrain, tick "set the level", choose a level from -1 to -20 and paint; the floor's
terrain follows the usual painting and borders, and undo and redo work as anywhere. Painting
below 0 is never refused and adds no water; when no water terrain lies at that level or higher beside the
painted cells, the bottom bar says so in one line, and the cells are painted all the same. The
**Abyss** (the red choice at the end of the level field, or the brush's "Paint the Abyss") paints
a hole with no floor, reserved for quests and zones to come: it is never a level the tools work
on, it refuses cells that hold a building, a prop, an actor or a flooring, and while you paint
its cells show as the dark, bottomless water, with no red mark over them. On its **Ramps** tab, a drag along the top of
a step (the cells a level up, where the ground steps down one level) makes them a ramp down to
the ground below, one cell deep (a click, one of a cell; at a corner it goes down the side the
camera is on; a drag that runs on past the step's end is cut back to it), and says why not when
it can't be (two levels down, two rows deep, nothing a level down, water, a building); a click
picks one (how uneven it is, "Another look", Remove or Delete), and painting another level over
one of its cells takes it away (with what lay along it). On foot a ramp is walked up and down
and along, never off its sides (under ground, a ramp on a tunnel's floor: see **Ramps underground**); props, trees and creatures stand on its slope. Its **Floors**
tab lays flooring on the ground out of doors (a pavement, a plaza, old ruins), the brush's
cells on their own level (never on a ramp's slope), clearing their trees: a tile, or a set of
tiles laid to fit (each cell the tile that fits the cells round it, the stroke laid again all
together as it ends, "Lay it again" another way), or "None" to take it away. A tile put by
hand ("Mirrored" mirrors it, its east and west swapped, before it's turned) can be put again
as a **symmetry** takes it round a centre: mirrored left-right or top-bottom, both mirrors,
a half turn, quarter turns, or all eight (both mirrors, both diagonals and the quarter turns:
a medallion, a rose). Picking one with no centre yet has the next click pick it ("Pick it"
does again): the nearest middle of a cell, middle of an edge or corner, shown with its lines;
quarter turns need a cell's middle or a corner. Then each tile put (or taken away with "None")
is put again where the symmetry takes it, mirrored and turned to match, where it lands on the
map (shown under the pointer), one click one undo step; a set laid to fit isn't mirrored.
Its **Jumps** tab makes jumps: a click on a cell, then one on another two cells from it in a
line on the same level, makes a jump between them, both ways (a click elsewhere starts again
there, a click on the first again lets go of it, as Escape does; where its other end could
go is marked, crimson where it can't), and it says why not when it can't be (on two levels,
water, a ramp, a building, there already). A click on an end picks it: "One way" (jumped
from its first end only, its little ramp there alone; "Turn round" for the other way),
Remove or Delete. Its ends keep their level: the brush paints their ground but never raises
nor sinks them (crimson under it), and a building put over one takes the jump away. On foot,
the arrow towards the other end jumps over in an arc, landing on its middle (when nothing
stands in the way there); a script's route steps a cell at a time and never jumps.

## Place and Select

**Place** puts a prop at the level (Q/E turn
it, Shift puts it where the pointer is within its cells); what lies along ramps (category
`ramp`: stairs, a mud slide) goes on the ramp under the pointer instead, or the one next to
the cell it's on (its foot, past its top), turned up its way and laid from its foot to its top
and end to end, the slope it'll cover marked as you point (crimson where it can't go); it says
why not off a ramp, on one that has its own already, or where something that doesn't stack is
in the way. Select drags it onto another ramp; it isn't turned or scaled. **Select** moves a prop or a
building to other cells (drag it, where there's room: its position in the inspector only
shows), turns, scales and deletes props, and a prop's Tweak (in the inspector) moves it
within its cells instead (drag it, or the inspector's x and z),
and its inspector edits the prop's record too: name, category, cells and height, blocking,
its light (the same window as the asset browser's), its sound and the asset-browser folder
it's in ("Move to a folder"), with "Save prop" (or Ctrl+S) writing the record. The pencil by
its id (in the inspector and on its row in the asset browser) renames it: its name, and its
id too, which moves its record (and its model's file when that's named after it) and follows
wherever it's named, on every map and template and in every terrain growing it, all written
at once. The bin by it deletes it with every use of it in the project: the dialog says where
it's named first (placed on which maps and templates, picked by tree areas, grown by terrains,
looked like by actors) and whether its model's file goes too, then all of it is written at
once. "Edit in
Blender" opens Blender on it, the add-on set up and the prop imported; what you change
there is written back to the project by itself (a moment after each change, and on
Ctrl+S: the .blend lives in `build/blender/`), into the space it came from (a placeholder
stays in `temporary/`), its record's facts and folders kept, and the editor shows it within
a second. In the browser the button opens a `battlefrontier://edit/<prop>` link, which the
desktop game answers (its release build sets the link up in the user's registry each time
it starts, a debug build only with `game --register-links`; `reg delete
HKCU\Software\Classes\battlefrontier /f` takes it away): Blender opens the same way, on
the project the desktop game was started in;

**Holds.** A container selected (a prop of the `container` category: the item ball, `item_ball`) has one more row in its inspector, **Holds**: the one item in it, picked from the items that aren't droppable (a gathered item, `source` `gather`, or one with no source; each by its name, its id on hover), never a droppable one, since creatures drop those and containers hold gatherable items ([content.md](content.md)). With nothing picked yet the row reads "(nothing yet)" and a warning says a container holds one item, always. A droppable item a container already holds (written by hand in the file) stays shown by its name, with a warning to pick another, and is never changed behind your back, so the content check can say it. Once picked, a hint says it's picked up on foot (A in front of it), once, and that the save remembers it emptied. The check's words for containers are in [maps.md](maps.md) (**Containers and gatherable items**), what the player sees in [game.md](game.md).

<!-- checked: 772c451+work | crates/game/src/mapedit.rs -->

## Build

**Build** (key 5, or 9) is the one place to build: with blocks, a cell and a level at a time, and the editor lays the walls, corners, roofs and stairs round them for you from the kit (`docs/modules.md`). It is one tool: a toolbar at the foot of the map for what you do often, and the side panel for what you rarely need. Esc, when nothing is being drawn, goes back to Select, and the place you picked is remembered for the next time, whatever tool or map you pick in between.

**The toolbar.** While you build, a row of icon buttons slides in at the bottom centre of the map (it slides away when you leave Build). Each has a tooltip with its key. From left to right:

| Place | Key | What it does |
|---|---|---|
| Walls | W | Add blocks (below). The default. |
| Floor | F | Lay the flooring picked in the panel on cells, as the Ground tool's Floors tab does. On the ground only: floors higher up arrive with their own card. |
| Doors and windows | D | Put a door or a window on a wall, anywhere along it (below). |
| Roof | R | Click a roof piece for the next shape that fits there, and keep it. Shift+click lets the solver choose again. |
| Erase | X | Take blocks out (below). |

After them come **level up**, the working level (a click on it goes back to 0; its tooltip says how many cells up that is) and **level down**; PageUp and PageDown (or + and -) do the same, and so does the wheel over the map with Ctrl held (it steps the level instead of zooming: a notch of a mouse wheel is one level, and a touchpad's small moves add up to one). Up stops at the world's top level and Down at its lowest, never the Abyss. The letters don't work while you walk the character, and they change nothing in the other tools. Key 5 and key 9 both open Build.

![The Build toolbar at the bottom of the map, Walls picked, and the Walls ghost over a cell of grass beside a pond](build-mode/toolbar-walls-ghost.png)

*The toolbar with Walls picked, and the Walls ghost over a cell of grass beside a pond. Taken by `tools/buildmodecheck.mjs`.*

**The side panel** holds only what you rarely need: the flooring picker while Floor is picked, the door and window picker while Doors and windows is picked, a folded **Old-style building** section, the warning when pieces can't be laid, **Re-roll**, **Re-roll detail** and the Solve settings. What a click does is the toolbar's place; pinning pieces is Alt held with Walls (below).

**Old-style building.** Maps made with the old Build tool load, draw and walk as before, and nothing in their files changed. Edit them through Select: pick the building and press **Edit** in its inspector, which opens the footprint-and-floors editor (the toolbar hides until you Confirm or Cancel it). A new old-style building starts from **New building** in the folded section. Such a footprint can't go on cells that hold blocks.

- **Walls (W):** point at the face of a block or of the ground. A ghost shows where the block will go: a see-through block in the game's toon look (lit like the rest, with no ink line and no shadow of its own), hidden by what stands in front of it; during a gesture it shows everything the gesture will do before you let go. It comes at once and is gone in 0.15 s once the pointer leaves. Erase's ghost is the blocks about to go, in amber with a solid amber frame round each one's edges, so it still reads over white walls (red where the block can't go), and the Ground tool's Floors brush shows its tile the same way (the tiles about to go, with "None"). What you do depends on where you press. Pressed on the ground, or on block tops lying on the working level's plane, a drag makes a rectangle footprint one slab thick on that plane (cells that can't take a block are skipped, and the status line says why). Pressed on a block's top off the working level, a click puts one block on it, and a drag up raises that top and the tops joined to it by whole slabs (the working level follows to the new top). Pressed on a side or an underside, a click puts a block against it, and a drag lays a run along the pointer's path. Nothing changes until you let go; Esc drops a gesture under way. Hold Alt to pin the pieces round the blocks instead.
- **Erase (X):** click a block to take it out. Drag to take out each block the pointer crosses, at the height it is on. Over a door or a window it takes that out first (below). Clicking the ground does nothing ("that's the ground, not a block"), and a block something stands on stays ("something stands on it").
- **Floor (F):** lays the flooring picked in the panel on the cells under the brush, as the Ground tool's Floors tab does: a tile, a set laid to fit, or "None" to take flooring up; one click or drag is one undo step. It works on the ground only: floors on block tops wait for a format of their own (**Not done yet**, below). Its ghost shows the tile on each cell the click lays, amber over flooring that "None" takes up, and red only off the map.
- **Roof (R):** click a piece and the next piece of the kit that fills the same blocks takes its place, kept by hand (the solver leaves it be and lays the pieces round it to follow; a piece its neighbours can't follow is passed over); click again for the one after, round and round; Shift+click lets the solver choose again. Each click is one undo step, and one that changes nothing makes none. The ghost shows the piece the next click would put as a see-through blue shape, not in the piece's own colours (which would vanish against the wall it replaces), and red ("no other piece fits here") where only one piece fits. At a set-back or a jetty the cycle offers their dressing pieces too (**Set-backs and jetties**, below). More roof shapes wait for the kit.
- **Doors and windows (D):** put a door or a window on the side of a block, at any point along the wall, not on a cell, so a front need not be symmetric. Pick the kind in the Build panel (the props of the door and window categories, doors first, by name; the first door when none is picked). Point at a wall: the ghost shows the kind centred on the pointer, with the hole it makes cut in the wall pieces round it. **Click** puts it there. **Press on one already put and drag** to move it; it keeps the point you took it by, so it doesn't jump to the pointer. **Erase (X)** over one takes out that one, before any block. Without a modifier the point is free, kept to sixteenths of a cell, so it saves exactly and never visibly steps. **Hold Shift** to snap: along the wall to the nearest quarter cell, to the middle of the wall's straight run or the middles between that and its ends, or to the spacing of a neighbour within a cell; up to the kind's own sill (a door's is the floor), or to the height of a neighbour. A wall piece where the solver had put a window and a door or window now cuts is made plain wall by hand in the same step, and the status line says so; undo gives the window back. The saved form is in [maps.md](maps.md) (**Format 6: wall openings**).
  - **Red:** the ghost turns red where one can't go, and the status line says why: its bottom is under the floor, the wall isn't open there (no block, or a block or the ground in front of it), it leaves the wall (past a corner, the end of the run or the storey's top), it overlaps another door or window, or the kind has no model. A refused click or drop changes nothing and makes no undo step; a refused drag leaves the door where it was.
  - **The ghost goes when the pointer leaves the view or the walls**, or another tool or place is picked (a drag under way keeps the door where it was last seen fit); a message the ghost gave on its own goes with it. The status line speaks again only once the pointer has moved off the point where a click or a drag was let go, so its answer ("put", "moved", or why not) stays until you move on.
  - **One click or one drag is one undo step**, with the window pieces it pinned. A click or drop that changes nothing makes none.
  - **Walls take their doors and windows with them.** Take out a block, or build in front of a wall, so that a door's or window's wall is no longer open, and it goes in the same undo step; undo brings the block and it back together. Re-solving the area ("Re-roll", a block changed nearby) never moves one: the solver doesn't see them.
  - **Walking.** A door through a one-block wall lets the walking character through when it is on both opposite faces of the block, within a quarter cell of the floor and across the middle of the face; a window, or a door on one side only, stays shut.
  - Maps made before this, and the old-style buildings' doors and windows, load, draw and walk as before.
- **Red:** the ghost turns red where the tool can't work. A block goes in open space only: not on water, a ramp, a building or the Abyss, not where a prop, a character, a floor or a jump stands in the way, and not past the map's levels. The status line says which, as you point and when you click. A refused click changes nothing and makes no undo step; in a gesture, the red cells are skipped and the rest is laid. **Amber** on a block to add is a hint, not a refusal: it would hang more than a cell past what holds it up ("this hangs 2 cells; a post or a deck under it?"), and the click puts it all the same.
- **One click or one drag is one undo step.** Undo puts the blocks and their pieces back exactly. A gesture is done when you let go, all at once: one undo step, and one window of pieces laid round everything it changed. A gesture that changes nothing makes no undo step. To add a course on a row, step the level up first (PageUp, or Ctrl+wheel over the map) and drag on the tops.
- **What gets laid:** after each change only the pieces in a small area round it are laid again from the kit, and everything farther away stays as it was. The new pieces show at once. The map saves them with the blocks (`docs/maps.md`, **Volume layer: blocks and their pieces**).
- **When the pieces can't be laid:** the old ones stay, their spots are marked in red, and the panel says how many. **Re-roll** lays the marked spots again with another seed (one undo step). The red marks are never saved. The starter kit can't fail, so this only shows up with a stricter kit (`docs/modules.md`).
- **Detail:** railings and other small pieces follow your blocks and strokes: after a change they are laid again in a small area round it, inside the same undo step. **Re-roll detail** (under the Build and Strokes panels) lays every detail piece again another way and moves no block, stroke or wall; it is its own undo step (`docs/maps.md`, **Detail layer**).

**How the pieces look.** Everything the kit lays is drawn with the game's toon look, as every prop and building is: the walls, the set-backs' kerbs and pent roofs, the jetties' soffits and brackets, the roofs and stairs, the strokes' pieces, the detail layer's railings, the plain boxes that stand in for a piece whose model is missing, and the doors and windows in their holes with their reveals. So they take the look's banded light and its ink lines (**Post-processing**, below): a tower or a jetty gets its outline where it stands in front of the ground and the sky, as the old buildings do, and a line along any fold sharper than the look's crease angle (an inner corner, a jetty's brackets), but none along the kit's rounded edges, whose two-segment bevels fold less than that angle. The ghosts alone are different: drawn see-through by the fade pass, they are lit toon with no ink line and no shadow (**Walls**, above).

<!-- checked: 8906f56+work | crates/world/src/laid.rs, crates/world/src/mesh.rs, crates/game/src/mapedit/ghost.rs, crates/render/src/scene.rs, crates/render/src/shader.wgsl, content/data/settings/world.json, tools/blender/make_block_kit.py -->

**Set-backs and jetties.** Make an upper storey smaller than the one under it (a tower narrowing as it rises, a terrace round a storey) or a cell bigger (a storey standing out over the one below), and the kit dresses the step by itself. At the foot of a wall standing back from the storey below, the terrace gets a stone kerb with a sill plate, or a tiled pent roof whose eave stands out over the terrace; under a wall standing a cell out over air, the lower wall's top gets a timber soffit with consoles against the wall, and the rim over the air a bressumer with a row of brackets. Each comes as a run, an outer corner and an inner corner, so the dressing goes all round a storey and into an L's notch, one kind from end to end. There is nothing to pick: they are pieces of the kit, laid where its recipes find the shape (`docs/modules.md`, **Set-backs and jetties**), and a stair, a wall one slab thick, an overhang two cells deep or a wall's foot on the ground never gets them. Which a set-back gets, kerb or pent roof, is the seed's choice: **Re-roll** may swap it, two set-backs of one tower may differ, and the **Roof** place cycles them by hand (at a set-back's foot the pent roof, the plain piece and the kerb; at a jetty's back the plain piece and the jetty piece). Undo treats them as any other piece. The sample is the map `setbacks_jetties`: a tower narrowing over three storeys, and a jetty along a front, round a corner and into a notch. Its limits: a room whose walls are two cells thick or more gets kerbs or pent roofs along its inside too; a hollow room standing back a cell from the storey under it gets none outside; a set-back along one side of a storey whose other sides stand flush ends its profile open against the plain piece; and the pent roof's eave hangs at about knee height over the terrace (whether the walker passes through it was not tried).

![A storey standing a cell out over the one below, the jetty's brackets along its front](build-mode/jetty.png)

*A jetty: the upper storey a cell out over the lower one, with the bracketed rim the kit lays along its front.*

![A glass door and two small windows put off the grid on a block wall](build-mode/door-and-windows.png)

*A glass door and two small windows put along a wall without lining up with its cells; the right-hand one was snapped with Shift.*

**Not done yet.**

- Floor lays flooring on the ground only; floors on block tops and upper storeys need a map format of their own.
- Templates don't carry the doors and windows put on walls: the blocks they stamp come without them.
- Key 9 is only Build's alias; Effects still has no key.
- More roof shapes (flat caps, other styles), round or deeper jetties and a corbel course wait for the kit.
- Light through a door or window hole, and how a hole cuts a half-timbered wall, have not been looked at in a render.
- While you walk the stand-in in the editor, PageUp and PageDown still step the working level as well as diving.

<!-- checked: 8906f56+work | crates/game/src/mapedit.rs, crates/game/src/mapedit/toolbar.rs, crates/game/src/mapedit/blocks.rs, crates/game/src/mapedit/ghost.rs, crates/game/src/mapedit/openings.rs, crates/game/src/mapedit/build.rs, crates/world/src/lib.rs, crates/content/src/model.rs, content/data/recipes/setback.json, content/data/recipes/jetty.json, content/data/modules/skirt_run.json, content/data/modules/ledge_run.json, content/data/maps/setbacks_jetties.json -->

## Strokes

**Strokes** (key 0) draws paths, rivers, walls and fences as lines of points. The editor changes the ground under paths and rivers, and lays a piece in every cell a stroke goes through. It has two modes, **Draw** and **Edit**.

- **Draw:** pick a **Style** (the world's stroke styles, `path`, `river`, `wall` and `fence` to start with) and, when the style allows more than one, a **Width** in cells (a path 1 to 4, a river 1 to 6, a wall or fence 1). Click points on the map. **Enter**, a double click or **Finish** ends the stroke, which needs two points or more. Backspace or Delete takes back the last point, and **Cancel** or Esc drops the stroke. Nothing changes on the map until the stroke ends.
- **Edit:** click a cell a stroke goes through to pick it (where strokes cross, the one last in the map's list, which is kept in order by style and then by points). Its cells light up and its points show as white marks. Drag a point to move it. **Narrower** and **Wider** change its width. **Re-roll** lays its pieces again with another `seed_salt`. **Delete** (or the Delete key) takes it away and gives its ground back. Esc lets it go. On a path, **Anchors** takes the places it must join, one a line (below), and **Set the anchors** keeps them.
- **Strokes are snapped to cells. They will not feel gridless.** A point snaps to the nearest middle, edge or corner of a cell, and a stroke goes through whole cells, side to side, never corner to corner: a diagonal stroke is a staircase of cells. The pieces sit in the middle of their cells. This is a grid tool with a line to draw it. It is not the free-hand, smoothly curving paths and walls of games like Tiny Glade, and we don't claim their technique.
- **What each style does to the ground.** A **path** paints its cells with its terrain (dirt) at their level, and fords any water it crosses. A **river** digs its cells down to one flat bed and fills them with water (below and in `docs/maps.md`). A **wall** or a **fence** leaves the ground alone and only lays its pieces. In the game, walls and fences are drawn and don't stop anyone walking yet.
- **Junction kinds.** Strokes of one style that go through the same cell join there. Each cell's piece is the one open exactly on the sides its strokes go on through: an **end** (one side), a **line** (two opposite), a **corner** (two others), a **tee** (three), a **cross** (four), or a single piece (none). A fence has a post at least every 3 cells. Two different styles can't share a cell (a wall across a path is refused, below).
- **One change is one undo step.** Drawing, moving a point, a new width, a re-roll, new anchors and a delete each change the ground and the pieces together, and one Undo takes all of it back.
- **What gets laid.** After each change only the pieces round the stroke as it was and as it is are laid again, along with those of other styles whose strokes go through the cells whose ground it changed. Everything farther away stays as it was, byte for byte.
- **When the ground can't be changed.** A path can't go on the Abyss or a building, though it crosses ramps. A river is dug with the Dig tool's own dig, so it can't go anywhere that dig refuses: a ramp, a building, the Abyss, a top something stands on (flooring, a jump's end, a prop, a character, a block) or below the world's lowest level. A stroke also skips water cells, even the sea's, though the Dig tool alone can dig the seabed (see "Dug ground" in [maps.md](maps.md)). The status line says where ("Stroke: the river can't go on 4, 7: a ramp is there"), and nothing changes. No undo step is made.
- **When the pieces can't be laid** (design decision D2): the ground is changed, but the old pieces stay. The panel says why ("The path pieces weren't laid (2 cells marked): …") and the cells the report names are marked in red until that style is laid again. The marks are never saved. The reports are:
  - two anchors of a path on parts that don't meet: "The path from 1, 1 can't join "cell:0,0" and "cell:6,4": a gap of 6 cells between 3, 0 and 6, 4". The two nearest cells are marked. Draw the path on across the gap, or change the anchors.
  - an anchor that isn't on the map, or isn't on the path or beside it;
  - a stroke that climbs or drops between two cells ("its pieces are flat");
  - a cell whose junction kind the kit has no piece for;
  - two styles in one cell ("one stroke piece a cell");
  - a window that can't be laid even at its widest: "The path pieces don't fit round N cells: the previous ones stay".

**Anchors.** A path's anchors are places it must join: `cell:x,z` (a cell), `actor:<id>` (where one of the map's characters stands) or `start` (where new games begin, when that is on this map). An anchor counts when it is on one of the path's cells or right beside one. Every anchor of a stroke must be on one connected run of path cells. When they aren't, the stroke reports the gap as above. A path with anchors makes the map format 5 (`docs/maps.md`).

<!-- checked: dbc756f+work | crates/game/src/mapedit/strokes.rs, crates/game/src/mapedit/stroke_edit.rs, crates/game/src/mapedit.rs, crates/world/src/stroke_layer.rs, crates/world/src/stroke_ground.rs, crates/world/src/curves.rs, crates/content/src/model.rs, tools/curvecheck.mjs -->

## Effects

**Effects** (no key: the ten digits are the other tools', so it is clicked in the Toolbox) puts particle systems on the map, the map's own `vfx` list ([vfx.md](vfx.md), **From a map: the `vfx` list** and **Placement: a point or an area**). Its panel lists the systems of both spaces (name, point or area, the temporary ones in their colour; hovered, the id and whether it loops or plays once) and, under **On this map**, the map's entries, each `1. meadow_fireflies at 18, 18 · loops`, an area one with its rect too, `· loops, 12 by 6 cells`.

- **Putting one down.** Pick a system in the list, then click the ground: a point system goes where the pointer is (to a hundredth of a cell, not snapped). For an area system, drag its rect: `at` is the rect's centre and `size` the drag, each side a quarter of a cell at least; a drag shorter than 0.4 cells both ways is a click, which puts it down at the system's own size, the entry writing no `size`. A place off the map is refused ("Effects: put it on the map"), and so is a system there isn't.
- **Picking, moving, resizing, deleting.** Click an entry's gizmo to pick it (a point system within 0.6 cells of its place, the nearest; else the smallest area under the pointer), or its row in the panel. Drag it to move it. Drag a corner handle of the picked area to resize it, the opposite corner holding still. Delete or Backspace, or the panel's **Delete**, takes it off the map; Escape lets go of the pick, and so does a press on nothing with no system picked in the list.
- **Its fields.** The picked entry's `at` (x and z, within the map), `lift` (cells above the ground, -10 to 20), an area's `size` (width and depth; **Its own** goes back to the system's own size and writes none), its user parameters as the Preview panel's fields (**Defaults** puts every one back to the system's) and **Delete**.
- **Gizmos.** A ring on the ground and the footprint of the system's `bounds` for a point system, the rect's outline for an area one; the picked entry brighter, with its four corner handles; the rect being drawn; and a ring where a click would put the point system picked in the list.
- **Undo and what plays.** Putting down, moving, resizing, deleting and each field edit is one undo step (a drag however long it lasts, a number typed or dragged in a field too). The map's systems are worked out again after every change, and after an undo or a redo: a move carries the playing system along without a restart; a resize or a parameter change starts that entry over; deleting an entry starts the entries after it over (their place in the list, and so their seed, changed); a placement taken back stops playing and one redone plays. The entry is saved in the map's `vfx` list and nothing else in the map's file changes. A system that plays once ends and is not played again until its own entry's system, size or a parameter changes, an entry before it is deleted, a record is edited in the Visual effects panel, or the map is opened again; a move does not restart it.

The checks drive it with the page commands `vfxplace:<id>@x,z[~w,d]`, `vfxmove:<i>@x,z`, `vfxsize:<i>~w,d`, `vfxdel:<i>` and `vfxsel:<i>`, and read the picked entry in `data-vfxsel` ([development.md](development.md)); `node tools/vfxplacecheck.mjs [--webgl]` is its check.

<!-- checked: afa5613+work | crates/game/src/mapedit/vfx_place.rs, crates/game/src/mapedit.rs, crates/game/src/mapedit/vfx.rs, crates/game/src/app.rs -->

## Trees, Build and Walk

**Trees** paints tree areas and edits their settings; the old-style **Build** (the folded "Old-style building" section of the Build panel, or a building's Edit in Select; see **Build** above) draws a building's
footprint, then designs it floor by floor: the floors above are cut away and the rest of the
map is darkened, and nothing lands outside the building. *Structure* is flooring, walls and
roof (a flat roof for a rectangle, if you want one), doors and windows (drag along an outside
wall, then pick an asset that wide), pillars, and cell by cell: *Flooring* (click or drag
over the floor's cells: each takes the flooring picked, or its floor's own again; a set of
floor tiles is one of them, "Flagstones: a set of 4, laid to fit": each cell painted takes the
set's tile that fits the cells round it, the stroke laid again all together as it ends, and
"Lay it again" lays the floor's cells of the set another way. Picked, a set shows its tiles
too, each to put by hand ("· by hand": just where it's clicked, as it's turned, "Turned 90°"
turning it a quarter more each click), for a mosaic or a symmetric design of one's own: a tile
put by hand stays as it was put (`by_hand`), and the set's laying round it fits it. Any tile
of no set can be turned so too, and mirrored ("Mirrored"), and put again with a symmetry as
the Floors tab does (its centre the floor's middle unless one is picked: "The middle" goes back
to it), a hole and the floor's own too; the editor lays the sets' tiles and puts the holes'
railings together as you build, and saves them with the building, so the game only reads
them; picking another flooring for a floor lays it afresh, with the tiles put by hand kept;
above the ground floor, "Empty: a hole" opens a cell down to the floor below, with the
railing picked under it (a style, or none; a hole painted again takes the one picked), never
where something stands; the walker can't step into one, nothing is placed over one) and
*Walls* (click or drag along the floor's walls: each segment's outside, or with "Inside" its
inside, takes the style picked, on this floor or on every floor at once; Style's "Inside"
gives all the inside faces one style, "As the outside" by default); *Inside* places what the
`Buildings/Inside` folder holds on the floor being designed (on its inner walls for things
that hang); *Outside* asks for a wall first (a court's walls count), then hangs what
`Buildings/Outside` holds on it or stands it on the ground up to two cells in front of it. Click a placed thing to select it: Q/E turn it, Delete (or its "remove" button)
removes it; unstackable props never overlap anything. Then "Confirm the building". A
building on the map is selected with Select: Edit (the same modes), turn (Q/E), move (drag
it onto free cells), delete. **Walk** puts a stand-in character on the map: the
arrows move it cell by cell (or freely, off the grid, the arrows combined and sliding along
what blocks, when the stand-in's record has "free movement" set in the asset browser; stairs,
jumps, ledges and the map next door are still taken by the step), and A speaks to what's in front (an actor, a sign: its events)
while cells stepped on set off theirs. Shift held (B on a controller) runs, a cell in just over
half the time. Facing a ledge a level high (the cell next to it exactly a level lower: never
two, never up; nothing in the way there), its arrow pressed again with Shift held (B) jumps
down it, up a little first, onto the middle of the cell below; a script's route never does.
Walking into a building, the floors above and the
roof fade away over half a second (a blended pass drawn after everything else, each pixel
once), and so do the walls facing the camera on that floor, down to their foot (a stub
showing where the room ends and where its doors are; their doors, windows and what hangs on
them go with them), so they hide none of the room; the rest of the map darkens and the view
comes a little closer; walking out brings them back the same way. Turning the camera inside,
the walls it faces then go down and the others rise back, fading (a wall goes once it faces
the camera well, rises once it hardly does: none flickers as the camera turns past).

## Events, Zones and the view

**Events** (7) is the actors and events: add an actor (click a cell) and give it a look, its
ways (still, an area to wander, a path of cells) and events; add an event (drag cells) and
write its script in the inspector, which names what's wrong as you type and runs it on the
spot while walking; the story's flags are listed there, to forget. "Sounds" and "Animate"
in the top bar turn the sounds and the rigged props' animations off and on. **Zones**
paints zones (and who lives there: morning, day, night) or, in "Link treelines", takes a
drag from a forest's edge onto a zone. "Creatures" lets them roam the map; "Debug" shows
every zone, tree area, link arrow and creature path. Right-drag pans, middle-drag turns
the view, the wheel zooms; the top bar's time slider (0:00 to 23:59) previews the light at
any time of day (the game itself follows the real clock), and the lamps light up from dusk
(Lamps lights them whatever the time); Ctrl+Z/Ctrl+Y undo and redo.

## Post-processing

**Post-processing** sets the toon look, the one the game draws every prop, building and creature with (the window says so under its title: "For every prop, building and creature: the game draws them all with this look."; nothing is ticked toon per asset any more, and the `toon` an old record carries is read as if it weren't there and never written back): the sun's and the lamps' light in steps (how many, how soft their edges), the shade turning a colour, a rim of light round the edge and a glint; ink lines ("Outline props, buildings and creatures") round it where it stands in front of what's behind it (drawn outside it: colour, width, opacity, how far behind counts) and along folds sharper than an angle; colour steps for the whole picture, toon or not (the world's light in bands, the colours kept; the interface untouched); and the clouds' shadows drifting over the world (how dark, how big, how fast, how much of the sky; cast along the sun's way from the clouds' own height, so they run on unbroken up a cliff, faint by moonlight; slowly changing shape as they go, layers of noise each drifting its own way); and the wind (the way it blows, a compass showing it, its strength and its gusts: at 0 the wind is even, the grass and props still sway together in waves rolling downwind; at 1 fronts of stronger wind roll by too, leaning them harder and making the water's waves and ripples bigger as they pass). Changes show at once; Save (or Ctrl+S) writes them into the world settings record, Revert drops them, Defaults starts over. Its toggle's tip at the top bar's right end says what the panel is for: "The toon look: how props, buildings and creatures are lit, and their ink lines; the clouds, the wind". <!-- checked: 9b92f15+work | crates/game/src/mapedit/post.rs, crates/game/src/mapedit/dock.rs, crates/content/src/model.rs -->

## Abilities, the Timeline, the FX editor and the World view

**Abilities** opens the Abilities window: every ability (a move record) of both spaces, one
picked to edit or a new one (new ones go to `temporary/` unless told otherwise): what it
does in battle (type, category, power, accuracy, PP, priority, target, the engine's effect
and its chance, contact, flags, the description), its level-ups (what it gains at move
levels 2 to 5, on top of the world's own growth), what it becomes (stronger abilities made
separately and named here, at a move level, with an item, or both), and "Edit the
timeline". The **Timeline** panel lays the ability's clips on tracks in time (the user's and
the target's animations, motions, FX, sounds, the player's inputs, the camera): add one at
the playhead, drag it along its track, set what it is and for how long; Play runs it on the
map with a stand-in user and target (any prop with a model, a rigged one playing its
animations, or a creature's picture; "Stand here" puts them where the view looks): motions
move them, FX frames play round them, sounds sound, input cues shrink onto their mark (Z is
judged against the window), the camera shakes or comes closer. A `vfx` clip plays a particle system on the actor's feet with its own values for the system's parameters, on the FX track in a colour of its own, the same particles at the same moment after a scrub back (`mapedit/timeline_vfx.rs`; see [vfx.md](vfx.md)). An fx clip's "Edit the FX"
holds the timeline still and opens the **FX editor**: the FX's meshes (a billboard, a flat
quad, a sphere, a dome, a ring) placed round the actor, dragged on the map or set by hand,
each with a flipbook of hand-drawn frames; the **Drawing** window paints the frame shown
(brushes, colours, an eraser, undo, the frame before copied), the frames before and after
ghosted, and plays them; "Export the flipbooks" packs every mesh's frames at a smaller
size (what the game draws; the drawn frames stay as the source). Abilities and FX save with
Ctrl+S (the browser keeps them). In battle an ability with a timeline plays it instead of
the engine's own animation (`world::timeline` is the maths both read): the stage runs its
motions, FX, sounds and camera, and its first input clip is the timing read (a tap, cast or
block at the beat with the clip's window, a charge over the clip, a rhythm of its beats); a
foe's ability asks the player to block at that beat; the ability lands at the clip's beat
(or the first flash on the target, or the end). **World** opens the World view across the window: the world this map is part of as
pieces on a grid, each showing its map's terrain, one coloured square per cell (a flat
slate block while a big map's chunks are still loading); the map being edited has a blue
outline and the selected piece a gold one, a crimson edge marks pieces that overlap, and
each name sits on a dark backing; seams green where the levels match and crimson
where they don't; drag a map in from the list, drag pieces into place (they snap to cells),
double-click a piece to edit that map, "New world" starts one with this map, "Save world"
writes `content/data/worlds/<id>.json` (kept in the browser). A map in a world is
never alone: the other pieces within the camera's reach are drawn where they lie, streamed
square by square like the open map, a little darker in the editor (the status bar names the
one under the pointer; a double-click edits it, the view staying put), their lamps lighting
across. At a seam on one level there's no cliff, and terrain borders and patterns run on
from one map into the next. Walk crosses into the next map at a matching seam without a
pause: it becomes the open map, the one before a map around it, nothing reloaded and
nothing moving on the screen (the map must be saved first). Save writes `content/data/maps/<id>.json` on the desktop; the browser keeps it
(below). Maps made here are the game's own content.

## Auto-save

**Auto-save**, next to Save, saves what's changed a moment (1.5 s) after the last click, key
or drag, with nothing held and nothing being typed into (a name half typed isn't a new
file): the map and its creatures, the world, the props, the world settings, the abilities,
the FX and the templates, new ones too, as each has its place in the project. It's on in the
browser, and on the desktop once ticked there (it writes into the project's folders; the
choice is kept). **In the browser** nothing asks where to save: each file is kept in the
browser's own storage (IndexedDB, `crates/game/src/keep.rs`) at its place in the project
(`content/data/maps/<id>.json`, a map's squares, a model, an FX sheet; a template deleted is
kept as removed), laid over the site's content whenever the page opens (the game plays it
too), and dropped once the site has the same record. Publish sends it; the Menu's **Saved in
this browser** lists it, downloads it as one zip (each file at its place) or forgets it all
(the page then opens again on the site's own). With `?saves=downloads` in the address, or in
a browser that keeps nothing, saving downloads each file instead, as the checks that read
downloads ask (`data-keeping`, `data-kept`, `data-keptwindow` and `data-autosave` for the
checks; the `kept:<path>` page command puts a kept file's text in `data-keptfile`).

## The asset browser

**Assets** (in the top bar, or drop a file on the window) is the asset browser: every prop
of both spaces as a detailed list (all of them, or the game's own or the temporary ones
alone: all · game · temporary by the filter), with its GAME or TEMPORARY tag, what it does
(blocks, unstackable, on walls, light; a character's or a creature's **free movement**:
the player's stand-in moves freely, not cell by cell, when it's set on it), its category
(picked from a dropdown of the types and their sub-types, as the Model requests' kinds and
varieties go: Characters, a character or a creature; Environment, flora, grass, a flower, a
tree, a rock; Buildings, their pieces; Props; with a search field pinned at its top, focused
as it opens: type to narrow the list), size, model or stand-in and folders, shown by folder
(`Buildings/Inside`, `Buildings/Outside`, `Nature`, `Town`...: a prop's `folders`, or its
category's). **Creatures** lists the creature records (each with its model, when a prop of the
`creature` category stands for it on the map, else its pictures; the folder's tip: "Every creature: its model (under Models: a prop of the creature category, one made by a request of the creature variety or dropped here), what it drops"),
its **Models** the creature props: drop a `.glb` on Creatures, or make a prop's category
creature, and a creature record is made for it (named as the prop, its stats to fill in), to
save with the rest. A creature's **Drops** open a window of what it leaves when it's beaten: each a droppable item (the picker lists only items whose source is drop), its chance in percent, how many come (the least and the most) and the prospecting it takes; Add a drop, × takes one out. **Items** (in the browser's top line, beside the spaces) lists every item with its category (the Bag's pocket), its cost, where it comes from (dropped, gathered or neither, never both) and the creatures that drop it. Under both, the content check's own words on drops and items show in red as you edit (a gathered item in a drop table, a rate past 100...), and the records changed save with the rest. Drag a row onto a folder to put the prop there too (a chip's × takes it out);
click a row to use it (the Place tool, or a building's Inside or Outside list when it's in
that folder); "light" on a row opens the prop's light (colour, intensity, range, cone, where
it sits and points) or gives it one; drop `.glb` files on a folder and each becomes a prop there, its footprint and
height measured from the model: written at once on the desktop (`content/`, or `temporary/`
with the box ticked), kept until saved in the browser (its record and model with it). On the
desktop, `data/props` and `assets/models` of both spaces are watched: a record or model
changed there (the Blender add-on's Add to project, a re-export) shows within a second. There is no toon tag to tick anywhere in the browser (not on a prop's row, not in a placed prop's inspector, not under Creatures): the game draws every prop and creature with the toon look, set for all of them in **Post-processing** (above), and a record that still says `toon` is read as if it didn't. <!-- checked: 9b92f15+work | crates/game/src/mapedit/assets.rs, crates/content/src/model.rs -->

## Publish

**Publish** (in the top bar) sends what's been made to the game's repository as a pull
request, for its maintainers to look at: only those who can write to the repository merge one,
so nothing gets into the game unreviewed. **Sign in** comes first (Publish waits for it), with
a GitHub account: a code typed on github.com/login/device, or a token pasted (classic, with the
`public_repo` scope; "Make one on GitHub" opens GitHub's page for one, the scope ticked). The
desktop starts with the code, the browser with the token (below). The sign-in is kept, until **Sign out**, in the user's own settings folder
on the desktop (`%APPDATA%\BattleFrontier\github.json`; `~/.config/BattleFrontier/` elsewhere),
never in the project; in the browser in the site's storage. Publish lists every file of
`content/` changed, in groups (maps and their events, props, creatures, models...), each
ticked to send or not. On the desktop: the project's folder against the commit its checkout is
on (read from `.git`; else main, and then removed files are left unticked, as they may be new
there). In the browser: what was saved there (each record as the editor holds it, models
dropped on the page, a chunked map's squares) against the site's own (its bundle, its
squares), on the commit the site was built from (Cloudflare's `CF_PAGES_COMMIT_SHA`, built
in; else main); a record gone is left unticked. Then a title, a description, and a tick that
it's your own work or yours to send (the Developer Certificate of Origin: the commit is signed
off as you, as the checks ask of every commit). Sent: on the desktop the names check first
(`tools/check-names.py`, when Python is there), then your fork (made when you can't write to
the repository, and brought up to date), the files, a tree on the copy's, a commit on its
commit, a branch `publish/<title>-<time>`, and the pull request against main, its link shown
(`data-signedin`, `data-signing`, `data-signincode`, `data-signinerror`, `data-publish`, `data-publishfiles` and
`data-published` for the checks; `github:BASE` points it at a stand-in). GitHub's calls are the
same on both: on a thread of their own on the desktop, the page's fetch in the browser. The
API answers other sites, but github.com's sign-in doesn't, so in the browser its two calls go
through the site's own address: a Cloudflare Pages Function (`functions/github/login/`, only
those two, nothing kept; `_routes.json`, written by `tools/cloudflare-build.sh`, keeps every
other address plain files but those and the model requests' calls to Anthropic, `functions/claude/`). github.com turns those calls away at times (429: it limits the
shared addresses Cloudflare's Functions go out from), so the Function asks for a code up to
three times; the editor asks whether it's been typed less and less often while turned away
(the waits doubling) and gives up after four refusals in a row, saying what to do instead; and
the browser's sign-in starts with a token, which goes from the page straight to GitHub's API.
Signing in by code goes through the repository's own OAuth App,
"Battle Frontier editor" (its owner's: on GitHub, Settings, Developer settings, OAuth Apps; its
"Enable Device Flow" ticked; no client secret, as the device flow needs none), its Client ID
(public) in `CLIENT_ID` (`crates/game/src/mapedit/publish.rs`); `GITHUB_CLIENT_ID` where the
editor runs or is built overrides it (a fork's own app, say). A token pasted signs in too. For merging to stay the maintainers', keep the repository's collaborators few
(a branch rule on main asking for a review stops anyone merging their own unreviewed).

## Review

**Review…** (in the top bar, next to Publish; `crates/game/src/mapedit/review.rs`) is the
other side of Publish: a maintainer looks at a pull request inside the editor. It's for the
repository's collaborators who can merge (GitHub says who: `write`, `maintain` or `admin` on
the repository; anyone else sees the list but can't open one). The window lists the open pull
requests; **Open** fetches what one changes (its files, from GitHub's `/pulls/N/files`; the
game's files at its head and the records as they were at its base, so each record's changes
are known field by field: `content::diff`), and **Open it in the editor** opens its content as
the game would be with it merged, in an environment of its own: the reviewer's editor is
parked as it is and comes back as it was when the review is left (**Leave the review**);
the review's content and files are its own, nothing of it is saved or kept (Save, Auto-save
and Publish do nothing there; Requests is locked). Every change shows where it is: a dot on
each panel's button that holds one (Toolbox for terrains and templates, Assets for props and
models, World for maps, Abilities, Post-processing...), hovered for how many; **ADDED**,
**MODIFIED** and **REMOVED** badges on records and assets (the Assets panel's **Changed in the
PR** folder lists the props it touches and names those it takes out); a dot by each section
and field that changed (a terrain's name, colours or look, a plant's card, a map's cells
painted, an ability's level-ups, an actor, an event: hovered, what changed, from what to
what). The same marks show your own edits while nothing's under review: what you've added,
changed or taken out since the last save (the content as last written is kept, and the
edits since are told the same way), a dot on each panel's button holding some, the badges
and dots by the rows, sections and fields, saying "unsaved" (the Assets panel's folder
then reads **Changed, unsaved**); they go as each part is saved. The Review window lists it all: the records by collection with their fields, the
assets, the code by area (the engine's crates, the tools, the site's functions, the
workflows) with each file's lines and its diff to unfold, and the rest (docs). **Review by
Claude** sends the whole of it (the summary and the diffs, the long ones cut) to Claude on
the user's own key (the browser through the site's relay, `functions/claude/`'s
`v1/messages`; the desktop straight to Anthropic with `ANTHROPIC_API_KEY`) and shows its
detailed review in a window: the content by collection, the editor's and the engine's code
file by file (what changed and in what way), the tools and checks, the risks and what to
look at, a verdict. Hooks for the checks: `data-reviewing`, `data-reviewpulls`,
`data-reviewopened`, `data-reviewdots`, `data-reviewclaude`, `data-ui-changed-…`; the
command `review:N` opens pull request N once GitHub lists it.

## Claude sign-in

**Claude sign-in** (in the top bar) is what the model requests run on, each user's own: until
there's one the **Requests** button is greyed out ("Only available with Claude subscription or
API keys"), and the button says what it's signed in with ("Claude: Max", "Claude: API key").
On the desktop it's Claude Code's own sign-in, as `claude auth status` tells (asked now and
then, and while its window's open): a Claude subscription, or an Anthropic Console account
(billed by the API). Its window opens Claude Code's login in a terminal of its own, which goes
on in the browser (Anthropic's own sign-in: the editor never sees a password or a token), then
asks every few seconds until it's done. A run goes on that sign-in: a subscription first, an
`ANTHROPIC_API_KEY` in the environment left out then (it would bill the key instead), and
without one, that key (`run_claude.py` logs what it's on). In the browser it's the user's own
Claude API key (Anthropic lets no other site sign in with a subscription): typed in the window,
checked with Anthropic, kept in this browser only (forgotten there with "Forget the key"); the
site has no key of its own, so nobody's run is ever billed to anyone else.

## The house style of model requests

Every model the **Requests** window makes comes out in the game's one art style: cel-shaded fantasy, semi-realistic for creatures, environment and lighting, toward Wuthering Waves and Genshin Impact. The pictures given give the subject and the shape, never the look: a photo or a picture in another style is translated into the house palette, textures and forms. The window's **Style** (smooth, low-poly, accurate, agentic) is the mesh's detail only, and nothing in a request (its kind, notes, details or pictures) turns the toon look or the house style off. A request made in stages with the director on has its work judged against the house style too, and work off it is sent back with the faults named. The guide is `tools/blender/house_style.md` and its recipe `tools/blender/requests.md`, "The house style"; the research behind it is `docs/research/house-art-style.md`.

## Model requests in the browser

**In the browser**, the requests' folder is kept in the browser (`crate::keep`, at the same
paths: the window works the same, never published, laid over nothing) and a run goes in a
sandbox of Anthropic's on the user's key (Managed Agents: `crates/game/src/mapedit/requests/cloud.rs`):
the agent ("Battle Frontier model requests", its prompt `tools/blender/cloud_agent.md`, its
tools Anthropic's own with the web's off) and its environment (the packages Blender needs on a
virtual display; its network the package registries, GitHub and Blender's downloads) are made
in the key's workspace the first time, found again by their names after, and made again when
the recipe changes. Start uploads the request's folder (and the props it made already, kept in
the browser), and the session's first message runs the desktop's recipe there: a checkout of
the commit the site was built from, `tools/blender/cloud_run.py setup` (the files in place,
Blender 3.1.2 for Linux fetched and checked against Blender's sum, run under Xvfb),
`run_claude.py --prompt` (the run started as Start starts it, its prompt written for the
sandbox's Claude to follow: no cargo there, the editor reads the model once it's back),
`run_claude.py --settle` (ended as a run here ends), `cloud_run.py outputs` (what's new or
changed, with a manifest of where each goes). The editor follows the session's events
(streamed, listed again after a break; a page opened again follows its run on): Claude's words
and tool calls go into the console, and the request scripts print each change they make to a
request (`[request] {...}`) and each log line (`[request-log] {...}`), which move its bar as on
the desktop. Once it's done its outputs come back (the renders into the request's folder, the
props and their models into the asset browser, saved at once) and the uploads and outputs are
taken off the key's files. A run is capped (the window's "at most", $15 at first: it stops
there); a request has cost $0.20 to $7.50 so far at the API's prices, about $2 typically.
Anthropic's API won't take agents', sessions' or files' calls from a page, so they go through
the site's own address (`functions/claude/`, only those, the key passed on and never kept).
`node tools/requestcheck.mjs` runs one against a stand-in for Anthropic.

## Requests

**Requests** (in the top bar) is where the
pictures of a creature, a prop or a floor go for Claude to model in Blender: drop PNG, JPG or WebP files
on the window while it's open (models dropped meanwhile still go to the asset browser, and
pictures go to it only while it's open). The first drop starts a request named after the
first picture; the next ones add to the selected request ("New request" starts another). A
request has a name (its id follows it while it waits), a kind (creature, prop, grass: a patch
filling its cells to the edges, as many as **Cells** says, so copies side by side join without
a gap, a grass prop; tree: its trunk and branches of mesh, its foliage clusters of leaves,
each a few curved planes crossing with their edges cut to the leaves' silhouette, painted
for the wind (the engine draws no camera-facing billboards for a model's parts, crossed
cards stand in for one); environment: what dresses the outdoors, rocks, bushes, flowers, logs,
trees; or floor set: a set of floor tiles, each a cell, laid to fit), its height in cells (not a floor set's), a style (smooth, low-poly, or accurate: as close to the pictures as it can be, whatever
it takes, with its model details: the body in one skin wrapped over a block-out and sculpted
to the pictures, its detail as curved cards), a creature's default pose (T-pose or as-is), how many shapes
to build it from (a range on a meter, or unlimited: as many as the design needs, up to about
100), notes, grass's and environment's **Variants** (how many more of it, each a prop of its
own, with Process multiple of each drawing) and **What changes** (how they differ: its size,
its colours...; else as Claude sees fit), and "This design is mine or licensed" (off by default: the model of someone else's
design goes to `temporary/`, never `content/`). A creature's **Draw the bones…** opens one of its
pictures large to draw its bones over it, a colour per part (leg, arm, torso, head, ear, horn,
tail, wing, and misc for a piece you name yourself): a click adds each joint, chained from the
root out, and a right-click ends the line. Claude works out which part of the creature each
line is on when it draws its own lines, and rigs the creature on them. It's kept
in `private/requests/<id>/` (`request.json` and the pictures, a WebP as PNG for Blender), never
committed. The **categories** (the files and the kit call them kinds) are **tabs** over the
list (All, then each category that has requests, with how many): a tab shows that category's
requests, and pictures dropped while it's shown start a request of it, its count a small tag;
hovering a tab puts its **edit icon** in the tag's place, which opens the category's window (All's: the **instructions for every
category**, whatever a request's; a category's with the same keyword replaces one). **+** first
in that row, in a box of its own, opens the **new request page** in place of the list (the
window opens on it while there's no request): the model Claude runs on (in a browser, the most a run may cost
too), the category and a variety of it (the tabs there have the edit icon too), then the
artwork dropped on the window begins the request, which takes what was picked (pictures
hovering over the window show a strip saying where they'll go; the model for a request's next
Start sits by its Start button). A request is always one of a **variety**: a category is never
asked for as itself, so each has a generic variety named after it. The categories are
**Character** (its varieties: character, the story's people; **creature**, one of the fields:
its prop gets the `creature` category and a creature record of its own is made for it, named
as the prop, its model standing for it on the map, its stats to fill in: it's in the zones'
pools at once), **Prop**, **Environment** (itself; and its **grass**, **flower**, **rock** and
**tree** varieties, each made its own way by the kit, with the instructions written so far:
grass's edges, pieces and density, a flower's stem, leaves, petals, heart and wind, a rock's
detail, colour, moss and plants, a tree's trunk, foliage, colours and wind) and **Floor set**.
A category's window holds what every request of it asks Claude, a feature each, a keyword
(fur, colour, the trunk...) and how a run handles it, added, changed or taken out as you like,
and the settings its requests are asked, lit from the window's own (height, cells, style,
pose, shapes, the bones, variants, drawn by the thousand, the lines checked first; those the
kit needs stay lit); then its varieties, each folded: its own instructions (with the
category's, which every variety gets; one with the same keyword replaces the category's), its
own settings beyond the category's (asked of every variety already), and how it's made (as
the category, unless it says: a pine made as a tree). The tab shown has its name white and
its count tag cut through to the background. The **+** on the
Varieties header adds a variety, named by the edit icon on its row (the icons say more on
hover). **+** by the tabs (or on the page) adds a category of your own, made as one of the
kit's eight (how it makes it and what it becomes in the game), its settings and instructions
that category's to start, with a generic variety. A request's Category row lists the
categories and the varieties of its own, the instructions it will get folded under it with
Edit…. The categories are `tools/blender/request_kinds.json`, which the desktop edits (commit
it to share what you've taught them); a browser keeps its own copy, which its runs are given;
requests from before (a creature, a rock, one naming no variety) read as the categories are
now, their ratings and lessons going by how a request is made (a rock's are the rocks',
whatever tab asked), or by a category of your own. The
The list shows each request as a card as wide as it, folded at first: its status
(waiting, in progress, failed, done) and its kind as tags, its name, an "i" with the rest of
what it asks for when hovered (its height, its style, its cells, shapes, variants, where its
model goes, its notes, its folder), and its button at the end, with a bar at its foot for how
far its making is, folded or not (what its runs have cost so far, small, at the bar's end:
each run's cost is kept with the request, `costs`, and in its panel the total unfolds into
each run's when there's more than one); unfolded, the file of the model it made (green) once it's
made, its drawings, and the models it made (the model and each variant, not its line work).
Its button is **Start** (**Cancel** while it's being made; one at a time):
Start has Claude Code model it by itself, unattended (`tools/blender/run_claude.py`, with only
the tools the recipe needs; **Claude:** at the top picks the model). One in progress has a bar
with the time left (the top bar's button shows it too); it ends done by itself once the model
is in the project, or failed (why, under it) when Claude ends without it, stops with an error,
isn't signed in, or goes 30 minutes without a word. The **console** at the window's foot shows
the request's log (`log.txt`, every line timed, the times greyed): Claude reached and the model it runs, what was
sent, each step and tool call, the end; Copy puts it all on the clipboard. A done request shows
the renders of its model and the prop it became ("Use it" puts it in the Place tool), and
**Make it again**: a box for what to look for and what to change, and **Make it again with
these comments**, a run that starts from the model the last one made (its script, its lines,
what it said) and changes what you say, keeping the rest; the comments are kept with the
request, and the runs after it are told them too. Any done one (but a floor set) has
Variants and What changes too, and **Make variants**: a run from the model made that keeps it as
it is and adds that many variants, the style, the notes and the rest as they were (queued
while another is being made); its panel lists the variants made. The **agentic** style
(after accurate; its info icon warns that it spins several agents, costs far more than any
other style and guarantees nothing) has it made in ten stages, a run of Claude on Sonnet
with one charge each (the study: the lines and the
shape planned; the breakdown: each contoured element cut out enlarged, contoured again
precisely and analysed, the research planned from it; the research: three researchers at once, the one stage that may read the
web, looking up what the design is drawn from, fetching reference pictures into the
request's folder within a room for them, and how-tos for the unusual steps; the review: the
lead checks what they found and sends them out for a second pass when something's missing,
else compiles it; the look: the colours and the materials; the detail: the detached parts, the fur, the
cloth; the merge: the plans checked against each other, into one; the body, built on the plan;
the dress: the detail on the body; the assembly: rigged, finished), the next starting as the
last ends, each planning in a file of its own under the request's `plan/` and noting its
guesses in a shared log; the panel shows the stages as chips, a done one clicked run again
with those after it, a failed one run again by Start. **A director judges each stage** (on
unless unticked): after each stage a run of Claude on Opus grades its work against your pictures and
notes, 0 to 100; under 70 the work goes back to the stage at fault with what to fix, the
stages after it following, a stage sent back three times stopping for you. After the last
judgment a retrospective keeps what the request taught, a few lines per stage, the how-tos
that worked and the reference pictures worth keeping, under `private/requests/.lessons/`,
which the next requests' stages read first; your rating of a finished model is kept against
the director's grade of it, so the director learns whether it's harsh or lenient
(`tools/blender/requests.md`, "Made in stages"). The request's panel shows its pictures (each
with its × and its bone icon, green once bones are drawn) and, below, the pipeline: the
newest image of the stages' work (a window follows it as it changes, zooming), the contours,
the front and the side, the renders, the links the researchers found, what the agent is doing
now and the director's last word; its card shows what its current run has cost, its panel
each run's stages. A tree's cells are its trunk's foot (what
stands below a character's height), not its crown's. A picture with several drawings of one
kind of asset (trees, bushes, rocks, plants) makes as many: tick "Process multiple" and Start
has each drawing made a request of its own (its crop, its name and height, the request's
settings); **Outline the drawings…** first, to make only some: a window with the picture
large, a line drawn round each drawing to make (a click a point, a right-click to close it),
each with its own height and cells, its picture cut to its outline, the rest left out (none
outlined: all of them); **Make them all** then queues them, to be made one after another. **The queue**, over the list, makes requests one after another with no Start for each:
while one is being made, the others' Start is **Queue** (the lines' "go on" and "Make it
again" are queued too, the note or comments going with them), and **Queue all waiting** puts
every request waiting to be made in it, in the list's order; it shows the one being made, then
each queued in its order (a place sooner or later, or out with ×), with **Pause** and
**Clear**. Each starts once the last has ended (made, failed, or stopped for a check of its
lines), and only while it's still to be made (one made meanwhile isn't made again); a request
split into several from the queue has its own requests made next. It's kept in
`private/requests/queue.json` for the editor's next run (`data-requestqueue` for the checks). A
floor set's pictures (a pavement, old ruins, marble, a wood tiling) become a set of floor
tiles: Claude breaks the pattern into cells, each tile's edges saying what fits beside it,
lays the set out by the game's rules to compare it with the pictures, and adds each tile to
the set; its panel lists the tiles and their edges, and "Use it" opens the Ground tool's Floors
tab with the set (in a building, it's in the Build tool's Flooring). The
window resizes every way. A request that failed for want of a sign-in has a "Claude sign-in…"
button, which opens the Claude sign-in. The recipe is
`tools/blender/requests.md`: a script per request builds the model from shapes in Blender,
renders it beside the pictures until it matches (reshaping it with any of Blender's tools:
edits by hand, modifiers, scripted sculpting), rigs a creature with an idle animation, and
adds it to the project; a Claude session asked to "make the waiting requests" follows it too.

## Builds

**Builds** (in the top bar; the desktop only, the browser's panel says why) builds the game
into a folder without the terminal, as the commands above build it. **Platform**: Desktop
(`cargo build -p engine-game`: the program with `content/` beside it, so double-clicking it
plays; `temporary/` too when "Placeholders" is ticked, for your own play only, never to share)
or Web (`trunk build`: the site's files, for any web server; its **Address** is Trunk's
`--public-url`). **Build**: Release or Debug. The **Folder** (typed, Windows' picker with
"Choose…", or `build/local/desktop`): a whole path, never the project nor a folder holding it,
inside the project only under `build/local/`. Optional: how many compile at once, and the
**compile cache** (`build/target-builds`: a folder of its own, since the running editor's own
program is locked and a build beside it couldn't replace it; the first build compiles
everything, the next ones only what changed). **Start build** compiles in the project, then
copies into the folder, with a bar (cargo's own count, then the files) and the programs'
lines. **Cancel** stops it at any point: every program of it (the compilers cargo started
too), what it made in the folder taken away and what it replaced there put back, the folder
as it was (leaving or closing the editor cancels one going on too). A build leaves
`battle-frontier-build.json` in its folder, listing what it made: the next build into it
replaces those, and only those (a name the folder has of its own is refused, never written
over). The settings are kept (`build/save/editor_build.json`).

## JSON

**JSON** (a toggle at the top bar's right end; `crates/game/src/mapedit/json.rs`; it opens as a window on the right) shows the files the open map is saved as, word for word as Save writes them, and lets you edit them as text. The **picker** at its top lists the **Map record** (`content/data/maps/<id>.json`), each **Chunk x,z** square of a chunked map (`content/data/maps/<id>/<x>_<z>.json`; a blank square has no file, so it isn't listed) and the **World** the map belongs to (`content/data/worlds/<id>.json`, when it is in one). One file at a time is in the box, since a square runs to tens of kilobytes. Under the buttons are the file's path and its size in bytes. **Copy** puts the whole text on the clipboard. The text is made again whenever the map changes (a brush stroke, Undo, another map opened) and while a change goes on, so it follows what you do on the map.

Type in the box, then **Apply** (or Ctrl+Enter; Apply is lit with a dot while there is text to apply). A map record or a square becomes the map at once, as one change: **Undo** takes the whole edit back, and Auto-save, **Save** and **Publish** treat it as any other edit (the file Save writes is the one the box shows after Apply). The world becomes the world's draft instead, with no Undo step: the status line says "Save to keep the world", and the **World** panel's **Save world** button writes it. Text that only differs in white space says "Nothing to apply".

Every object or list that spans several lines has an arrow in the gutter left of the box: click it to **fold** that part to one line, and again to open it. A folded part reads like `"terrain": [ … 64 items ],` (`… 4 fields` for an object), so a square's 64 rows of numbers take one line each instead of thousands. **Fold all** folds every such part but the file's own braces, and **Unfold all** opens them again. Nothing is folded when a file is picked. Folds are kept for the file while it is in the box, through the refresh, Reload and Apply, and dropped when you pick another file in the picker. Folding only changes what the box shows: **Copy**, the byte count and **Apply** always work on the whole file, folded parts included, so you can edit above or below a fold and Apply as usual. A folded line can't be edited: if you change, split or delete it, the box says in red, for example, "terrain[3] is folded and its line was changed or taken out; unfold it to edit it", and Apply is off until you put the line back or unfold that part. While it is so, the gutter shows no arrows: put the line back as it was and the box reads again, with everything else you typed; **Unfold all**, **Fold all** or **Reload** instead make the box again from the whole file, and what you typed since the line changed is dropped (the hover text says so).

An Apply that is refused changes nothing and says why in red under the box; the text stays as typed, to be put right:

- JSON that can't be read, with its line and column.
- Text the content check finds a problem in that the file as it is didn't have (a level out of range, a row too long, a row too short for the square). A map that is already wrong somewhere, route_1 for one, can still be edited elsewhere.
- A changed `id`, for a map, a square or a world: it is the file's name, and a new one would save a second file. A square's `map` and `chunk` place, and a record's `chunk` size, can't change either.
- A square the map no longer has: Reload, then pick again.

If the map changes while the box holds text you haven't applied (a brush stroke, Undo), the typing is kept and the panel says "The map changed; Reload to see it". **Reload** puts the file as the map is now over the typing. Picking another file in the picker drops the typing too.

The **Content** browser's JSON (the Menu's Content, one record's text) is now selectable and copyable text too, though still read-only: records of creatures, moves and the other collections are not edited from the editor yet.

## Visual effects

**Visual effects** (a toggle at the top bar's right end; `crates/game/src/mapedit/vfx_edit.rs`; it opens as a window) edits particle systems (`data/vfx/<id>.json`) and the emitters they share (`data/emitters/<id>.json`) as a node graph, with no JSON typed. What the records hold is in [vfx.md](vfx.md); how the graph maps onto them is in `docs/research/vfx-node-editor.md`.

**Opening one.** The picker at the panel's top lists every system and shared emitter; the asset browser's **Visual effects (n)** (in its top line, next to Items) lists them too, with their space and a change badge, and **Open** shows one here. **New**, with an id typed beside it (lowercase letters, digits, `_` or `-`, not taken), makes a system in `content/`: a two-second loop at a point (`"loop": true` in its file), no emitter yet. A file without `loop` still plays once, so the committed one-shots are untouched.

**The graph.** The **Graph** tab has two views of a record:

- **The system's view:** the system's own node, a node per user parameter (`User.<name>`), a box per emitter with the events its modules raise and its handlers (an event is linked to every handler listening for it), and a node per system a handler spawns. **Add emitter** adds one. Where each node is drawn is kept in the record's `layout`.
- **An emitter's view** (double-click an emitter's box): its four lanes in the order they run (spawn, update, particle spawn, particle update), then its renderers and its handlers, each a stack of nodes in list order. **Add** puts a module of the catalogue in a lane it may stand in, a renderer or a handler. Drag a node to reorder its stack, or a module into another lane the catalogue allows. A user parameter linked into a module's input binds it (`{"user": "<name>"}`).

An emitter that **extends** a shared one shows what it inherits dimmed and read only; **Inherited** overrides a list (copies it, to change), reverts it, or clears it, and opens the shared emitter (so does a double-click on a dimmed node). **‹ Back** returns to the system's view, or the record opened before.

On the canvas: the wheel zooms about the pointer; a middle or right drag, or Space with a left drag, pans; **Fit** shows everything. A click picks a node (Shift adds), a drag on nothing draws a box round what to pick, Delete deletes what's picked. A link is drawn from a pin to one of a type it fits (green), and refused with the reason when it doesn't (red, "Not linked: …"). **Comment** puts a note on the canvas (double-click it to type) and **Group** draws a box round what's picked, which takes what it holds when dragged by its title. Both are kept in the record's `notes`. Every change is one step of the panel's own **Undo** and **Redo** (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y while the canvas has the keyboard; the map's keys wait meanwhile).

**Parameters and values.** In the system's view the **Parameters** panel on the left adds, renames, retypes and deletes user parameters, with their default, range and an enum's names. The node picked shows its fields over its rows (closer than 80% zoom): a module's inputs as constants within their bounds, or bound (its "bind" menu) to a user parameter, an attribute, a range or a curve; a handler's event and `from`; a renderer's fields; in the system's view, the system's own duration, loop, seed and placement (point, or area: then its distribution, random, grid, jittered or edge, its spacing in cells, its jitter for a jittered or edge one, 0 to 1, and its default size, width by depth in cells; each edit one Undo step, a spacing or a side under 0.1 cells set to 0.1; back to point the rows go and the block stays as written, as the JSON tab shows), and an emitter's particles and the shared emitter it extends (a handler's actions are added in the JSON tab). What the content check says of the record is shown live, on its node in red, and listed under the canvas.

**JSON.** The **JSON** tab shows the record as Save writes it, with what's been changed here, to read or edit: **Apply** (Ctrl+Enter) reads the text back as one Undo step, and refuses text that isn't the record's JSON, another id, or a problem the content check finds that the record as it is hasn't (it says why, the text kept to be put right); **Reload** drops what's typed.

**The preview.** A system has a **Preview** panel on the right. **Play on the view** plays it, as changed here, at the camera's target on the map, drawn as the game draws it: glow, bloom and the particles' lights. An area system plays over its own size round the target; its rect is not outlined yet. **Pause**, **Restart**, the **time** slider (scrubbing plays it again from its seed to the time picked, so the same seed gives the same particles), the **seed**, and its user parameters as sliders. **Pixelation** draws the view in the game's big pixels while it previews, put back after. **Simulation only** leaves the renderers out and draws the particles as dots in the panel. A system that ends starts over; the preview stops when the panel closes. After an edit, a new seed or a parameter it plays again from its seed to where it was, at most 10 s on (a loop at the same point of its loop), so an effect left looping never stalls the editor.

**Saving.** A change goes into the content at once, so the change marks, Auto-save and Publish see it. **Save N changed** in the panel, Ctrl+S, or Auto-save writes it into its space (`content/` or `temporary/`) on the desktop; in the browser it's kept there (or downloaded, `?saves=downloads`). **Publish** lists the files under "Visual effects", and **Review** of a pull request shows what it changed in a record, field by field, in the panel and on the asset browser's rows (the panel's toggle has the review dot). A record can't be deleted from the editor yet.

**The check.** `node tools/vfxeditcheck.mjs` (on the built site, `trunk build --release` first) does it all in the browser with no JSON typed: on a made-up grass map it makes a system with New, adds an emitter, opens its view, adds a `spawn_rate` module and a sprite renderer from the Add menu, goes Back and saves; the file kept in the browser is the system as made, a loop at a point as New makes it. It plays the preview and sees its particles alive (the hook `vfxpreviewalive`: `vfxalive` is the map's own systems'), drawn as a batch, and seen: with the panel docked along the bottom (floating, it covers the view's middle, where the preview plays), pixels round the view's middle light up; then it loads the page again, opens the system from the asset browser and finds the same record and graph. Screenshots go to `screenshots/vfxedit-*.png`.

<!-- checked: afa5613+work | crates/game/src/mapedit/vfx_save.rs, crates/game/src/mapedit/vfx_view.rs, crates/game/src/mapedit/vfx_fields.rs, crates/game/src/mapedit/vfx_preview.rs, tools/vfxeditcheck.mjs -->
