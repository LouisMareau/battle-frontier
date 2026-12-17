# Development

How to build, run and check the game, the desktop flags and browser hooks the checks use, and how the site is checked and deployed. Moved from the README, text unchanged.

## Running it

Needs Rust (stable, with the `wasm32-unknown-unknown` target), [Trunk](https://trunkrs.dev)
for the web build, Node 22+ and a Chrome for the checks. Build output goes to `build/` (set in `.cargo/config.toml`, with 8 parallel jobs).

```bash
cargo run -p engine-content --bin content -- check   # what's in content/ and temporary/, every broken reference
cargo test -p engine-core              # the battle rules on their own fixtures: 15 tests, incl. 60 simulated battles and every mechanic
cargo test -p engine-world             # maps: records round-trip, tree areas
cargo run -p engine-game --release     # the desktop game (run from this folder, or set GAME_ROOT)
cargo run -p engine-game --release -- --explore [ID]   # straight into the overworld (the saved map, or ID)
trunk build --release                  # the site in build/dist/ (content/ only, never temporary/)
node tools/serve.mjs                   # serves the site at http://localhost:8080, with temporary/ next to it
node tools/check.mjs [seconds=60]      # plays battles in a headless Chrome (needs creatures and encounters), frame times -> screenshots/
node tools/frames.mjs [encounter]      # frame times of one encounter, second by second
node tools/perf.mjs [tile=4] [size=3840x2160]   # how fast it draws, uncapped: menu, map views, editing (a prop, strokes of each kind, an undo), walking, a battle; webgl=1 on WebGL 2, map=floor_test on the watercheck's sea and lake over floors 0 to -8 (the water's frame-time gate: docs/research/ocean-waves-baseline.md), vfx=2000 with 2000 glowing particles at the map's middle in the editor's scenes
node tools/mapcheck.mjs [map=ID]       # drives the map editor (paint, levels, props, trees, undo, download)
node tools/buildcheck.mjs              # drives the Build tool (footprint, doors, floors, confirm, walk in, turn, move)
node tools/tilecheck.mjs               # cell by cell: flooring, wall styles, a hole upstairs (walked up to)
node tools/floorcheck.mjs              # floors laid with a set of tiles: a house's floor painted all over with the flagstones, every two cells side by side agreeing (each long slab whole), laid again another way, a slab put by hand staying as put, a long half put mirrored across the house's middle with the set laid round both; the grass out of doors laid so too (the Ground tool's Floors tab), a cell taken away, halves put with quarter turns round a corner picked on the map and with both mirrors, taken away all round and undone in one step; the tiles, turns, mirrored and hand-put ones in the download
node tools/curvecheck.mjs              # the curves layer: paths with every junction kind, a walled yard, a fence with its posts, a river dug from a hill down to the sea, sockets mating along every chain, the ground under strokes kept and given back, a path changed touching nothing outside its window, a fence re-rolled, an anchored path and its gap report, a delete and one undo, the same strokes giving the same pieces, the game drawing them without running the solver
node tools/goldencheck.mjs [fixture=PATH] # the solver's golden cases (crates/world/tests/fixtures/wfc_golden.json: floors, the block house's volumes, a yard's paths, wall and fence, the block house's detail) laid in the built site exactly as `cargo test` lays them (tests/golden.rs): the same lines native and in WebAssembly
node tools/wfccheck.mjs [native] [fixture=PATH] # the solver's whole check, before a pull request touching solving or a kit (about 26 s with the site built, 9 s of it the fuzz harness): the fuzz harness (the `volume_*`, `curves_styles` and `detail_edits` specs) held to its committed limits (crates/world/tests/fixtures/wfc_thresholds.json; its table printed; WFC_FUZZ_REPORT=1 for the limits to commit, WFC_FUZZ_CASES=10 a deep run), the walkability oracle (unreached floors against the solver's connectivity, every committed map and random blocks), the golden cases natively and in the built site (native: skip the site); cargo test runs all but the site part in CI
node tools/wfcbench.mjs [only=TEXT]     # the solver's benchmark in the built site (crates/world/tests/fixtures/wfc_bench.json), a table row per spec; natively: cargo test --release -p engine-world --test wfc_bench -- --ignored --nocapture (docs/research/wfc-benchmark.md)
node tools/rampcheck.mjs               # ramps: one dragged along a step's top, refused two levels down, two rows deep or where nothing's a level down, walked up, down and along (not off its sides, nor up the cliff beside), picked, smoothed, removed and back, saved; stone stairs from the asset browser refused off a ramp and laid along one (every tread stone, flush at its foot and top), a mud slide on one rising west, both saved; gone when a cell of it is painted to another level, the stairs with it
node tools/undercheck.mjs              # dug ground: on a made-up mountain, in up a mouth's dug ramp, along a tunnel, up a dug ramp into a cavern and out again, the walker's floor and height a level up at each ramp, never through a wall nor onto the top; the ground over it cut away (no sky through the hill) and back outside; saved with each ramp's floor, opened again the same
node tools/abysscheck.mjs [--webgl]    # the editor's Water on Hidden: the Abyss a dark void (its closing top and walls) and a cliff of the sea's own terrain under it not sea-blue; the same pixels with the Water on Normal printed as a baseline
node tools/grasscheck.mjs              # grown grass as copies: a field of a made-up 16,000-vertex grass, culled on the GPU, its vertices within what the picture shows near, mid and far (the finest levels up close, none far off), the frame rate, no error
node tools/grasscheck.mjs --wind [--webgl]  # the engine's own blades keep their length in any wind: from straight above, calm and in a gale with its strongest gusts, the blades laid over but no outline longer than a blade (a cell's pixels from the editor's grid); then every kind of plant as the author grows it (Meadow grass, Tall grass, a poppy, a tuft painted for the wind) calm, in the author's wind and in gales three ways, side-on and from the game's camera: never taller on screen than calm (how far they reach across is printed, not checked: one lying over sideways may look longer from the game's camera, which sees it standing foreshortened); --webgl: on WebGL 2
node tools/bladecheck.mjs [--webgl]    # a meadow made on the GPU: a field of grass, daisies and poppies, culled on the GPU, the finest templates up close and the simplest far off, only a few of a cell's blades from the farthest, its vertices within what the picture shows, the frame rate, no error; the blades swaying in the wind up close (the picture changing moment to moment), still when the wind is calm and when the plants are rigid, giving way round the walker's feet (the picture there differs with the trampling on and off, not further off); --webgl: on WebGL 2 (WebGPU hidden), culled on the CPU patch by patch
node tools/vfxlight.mjs [--webgl]      # particles as fake light: a system of its own spawned (`vfx:`) on a made-up grass map; at night its additive cloud shines and blooms (brighter round it than its glow 0 copy), on WebGPU lights the ground beside it, tinted its colour (dark with `indirect:off`), its light renderer lights the ground like a lamp (the Particles budget's 4 lights), by day the lit cloud takes the day's light and the additive one adds as much as at night, in the overworld drawn with the pixelation off and on (0.35); --webgl: on WebGL 2 (WebGPU hidden), drawn and blooming, nothing beside it lit, the frame keeping up
node tools/jumpcheck.mjs               # jumps: two clicks two cells apart over a ditch, refused onto another level and into a pond (saying why), jumped over and back on foot in an arc, a ledge jumped down with Shift (not without, never back up), one way (there, never back) and turned round, an end's level kept under the brush, removed with Delete and back with an undo, saved
node tools/divecheck.mjs               # diving: the water stops a walker with no diver; with one, out onto the sea, down a level at a time to the floor (sinking softly, the camera following, the depth beside the map's name), no deeper than the floor, not ashore under water, walled by a shallower floor, never into the Abyss, up to the surface and no higher, bobbing there with the sea's drawn waves (`walkerbob`; none ashore), ashore
node tools/clipcheck.mjs               # the walker's clips (`clip`): standing, walking and running (each one unbroken run of its clip), a jump over a ditch and its landing (none when it walks straight on), down a ledge and its heavier landing, a clip played once (`act:pickup`) holding it still till it's over and one nobody knows refused, swimming at the surface and under it with nothing played once there; the stand-in walking without the hero's record, posing nothing (`animated` 0), then the hero's record given the flag pole's rigged model: posed every frame (`animated` 1), the flag's cloth drawn where the walker stands, wherever it goes; then the hero as committed: posed, walking, drawn where it stands and about 1.5 cells tall on the screen
node tools/levelcheck.mjs              # painting levels: the brush on the cell under the pointer, on its own ground, whatever the level picked (raised from the lowland, sunk from a hill's top), a stroke held still painting its own cells and no more, ground raised to meet a hill's top joining it with no seam, a pit sunk below 0 and the Abyss painted in it (both found by the pointer), saved
node tools/zonecheck.mjs               # creatures roaming, the debug view, a zone painted and linked to a treeline
node tools/menucheck.mjs               # the main menu: Continue, New game (and its question), the Options kept, the Editor's welcome and Menu, where new games start ("Start new games here", picked on the map: clicked, dragged to face a way, turned, marked, in the World view), Publish in the browser against a stand-in GitHub (its sign-in starting with a token, signed in by a code instead, the start saved sent as a pull request from a fork, signed out; a code GitHub keeps turning away given up on, a token pasted), and what the editor saves kept in the browser (nothing downloaded: a cell painted saved by itself, all of it there when the page opens again, listed in "Saved in this browser", one zip of it, then forgotten)
node tools/padcheck.mjs                # controllers (stand-ins for the Gamepad API): taking over and handing back, the menu, the Options, the overworld
node tools/hudcheck.mjs                # the overworld's HUD: its groups, Esc, the Team's list, always a main, the last battles, View all's board of cards (its order, sorts, a type, a card's pin, a creature's details and moves, one lost for good), a controller; the pixelation (as dense as asked, with the camera's zoom: hook `pixelzoom`) and LCD, an Options category closed and opened
node tools/watercheck.mjs              # the wind and the water: inland foam on the shore the wind blows to, the sea rougher onshore than offshore, the tall grass and trees swaying (still when calm), a leaf made two-sided fluttering as one (its back never through its top), the clouds' shadows drifting the wind's way, changing shape, unbroken across a cliff, the water over its floor, the shore's swash and the damp sand a set's swash leaves (part 5d2), the gusts, the shore at the surface, the sea's crests keeping their spacing as it shoals (part 5g), the sky the sea mirrors and the sun's streak in steps, wider in the wind, none on the foam (part 5h), foam on the open sea where its waves squeeze it and its trail half a second on (part 5i), the sea's surface moved by its waves near the eye with no sky showing through it on the shallows seen low and rising and falling against a cliff (part 5j, the `wave_test` map), the Post-processing window's Wind; ANGLE=vulkan runs --webgl (and perf.mjs webgl=1) on ANGLE's Vulkan, where its D3D11 hangs the page
node tools/surfacecheck.mjs            # the water's surface: the sea's at 0 and a plateau lake's at its rim (red posts hidden just under, seen just over), the water darker over deeper floor, the Abyss darkest, water painted into a dry pit filling it to its rim
node tools/jsoncheck.mjs [--webgl]     # the JSON panel: the map's record shown as big as its file, one level character changed and applied (the download has the new level, the view the raised cell), one Undo taking it back (the download word for word the file), broken JSON refused with its reason and the text shown unchanged, then the folding (Fold all puts the record's lists and objects on one line each, the name typed beside them is applied with the folds kept, Unfold all opens every line, the arrow by "levels" opens its rows); --webgl: on WebGL 2
node tools/layoutcheck.mjs             # the editor's panels: as they first come, floated and docked again, dragged onto a side and out into a window, closed and opened, pinged, the toggles' names folded, all kept after a reload; what's selected (props, the buildings, the map) fitting the Inspector
node tools/assetcheck.mjs              # the asset browser: folders, a row dragged, a .glb dropped in, unstackable, saves; the Requests button greyed out with no Claude sign-in
node tools/dropcheck.mjs               # items and drops in the asset browser: the Items folder (category, cost, dropped or gathered), Tumbelin's Drops window (its picker only droppable items), a drop added, a rate past 100 and an item set gathered while dropped shown in the content check's words and put right, the creature and the item saved (downloaded)
node tools/terraincheck.mjs            # terrains of their own: Tall grass duplicated (its group of two), the Terrain window, a new kind from the Volcanic rock preset painted (a right-click on it picks it), the brush pinned at the Toolbox's foot; a map in bands of looks of their own at noon and at night, what glows (cracks, veins, lava) shining at night where the grass is dark
node tools/reviewcheck.mjs             # a pull request reviewed in the editor against a stand-in GitHub (the collaborator signed in beforehand): the open pull requests listed, one fetched whole (its files at its head, its records at its base) and opened read-only in an editor of its own, the panels' buttons dotted, the terrain changed marked and the one added listed, the Assets panel's "Changed in the PR" folder, every change listed with the code's diffs, Review by Claude (Anthropic at a stand-in behind the relay's path) in its window, the review left and the editor back as it was
node tools/relaycheck.mjs              # the site's relay to Anthropic (functions/claude/), as Cloudflare runs it: only the requests' calls go on, only from the site's pages, only the API's headers (the user's key, no cookie), the answer streamed back as it is (CI runs it)
node tools/requestcheck.mjs            # a model request in the browser against a stand-in for Anthropic: the Claude sign-in's key (a wrong one turned away, the right one kept), a picture dropped, Start in the cloud (the agent and its sandbox made once, the files mounted, the commands sent, the events followed into the bar and the console), its outputs back as a prop, kept after a reload
python tools/blender/test_run_claude.py # the Requests window's runs against a stand-in for Claude Code: done, failed (each way), cancelled; the lines checked first; made again with the user's comments; split into a request per drawing; made in stages; the user's bones; the user's own sign-in (a subscription before an API key in the environment)
python tools/blender/test_cloud_run.py  # a run in the cloud's own steps: setup (the files, Blender's wrapper, the cloud's note), run_claude.py --prompt and --settle, the outputs and their manifest
cargo test -p engine-game -- --ignored shot   # the desktop-only windows drawn on the GPU, no window opened (build/shots/requests-bones.png; SHOT_PICTURE: the picture)
cargo test -p engine-game -- --ignored real_build   # the Builds panel's build for real: a debug desktop build into build/local/test, then one cancelled as it compiles (the folder as it was)
node tools/worldcheck.mjs              # the World view: a piece dragged into place (its terrain picture kept), the pieces showing more than one terrain colour, the world saved, a walk across a seam into a chunked map
cargo run -p engine-content --bin content -- chunk MAP    # a map stored as chunk files (unchunk: rows again)
cargo run -p engine-world --bin export-glb -- map test_meadow   # a map (or prop ID, props, building MAP ID) as .glb for Blender
cargo run -p engine-world --bin bake-maps   # lays the floors and railings of maps saved before the editor kept them (--temporary: temporary/ too); writes only what changes
cargo run -p engine-world --bin bake-maps -- --rename old=new   # after a module id was renamed (old= with nothing after it: deleted, its nodes laid again) in content/data/modules/: puts the maps that lay it right, only those; see docs/modules.md
node tools/shot.mjs "map:test_meadow"  # one screenshot of a state, from commands
```

## Desktop flags and browser hooks

The desktop build takes `--preset ID` (start that encounter), `--auto` (the AI plays your
side), `--time HH:MM` (or morning, day, night: a fixed time of day, for tests), `--levels 1-5` (every move at that level), `--maps [ID]` (the
map editor), `--requests` (the map editor with its Requests window open), `--mute` (no sound at all),
`--exit-after SECONDS`, `--stats` (frames per second, the worst frame
gap and the time each frame keeps the processor busy, printed every second) and `--no-vsync`
(draws as fast as it can, not at the screen's rate: with `--stats`, what the machine could
do). The release build has no console: when it stops on an error, the reason is added to
`build/crash.log` in the project, timed. The browser build takes the same as
`<body data-cmd="start:ID;auto:1">` (also `editor`, `maps`, `map:ID`, `battles` (the test
battles), `explore[:ID]`, `forget`, `back`, `scale:50-100`, `shadows:off|low|medium|high`, `particles:few|normal|many` (the Options' Particles: how many of the effects' particles are spawned and how many of their lights drawn), `vfx:ID[@x,z][&Name=value...]` (a particle system spawned by id, at that point of the ground or where the camera looks, with its user parameters; `vfx:off` clears them; in a battle, the editor and the overworld) and `waves:0|1|2|3|4`: the sea's waves moving the water's surface up and down near the eye (4, the default) or the surface flat (3), summed, mirroring the sky and the sun's streak and foaming where they squeeze the water, with the water's grain on it (Perlin noise, very light by the shore, stronger out on open water; 3 and 4) or without (2), summed alone with the old glint (1), or
painted on its phase alone as before them (0)) and
writes `data-state`, `data-round`, `data-fps`, `data-maxgap`, `data-cpu`, `data-cpupeak`,
`data-draws`, `data-tris`, `data-shadowtris`, `data-culled`, `data-vfx` and `data-vfxalive` (the particle systems playing and their particles alive: in a battle, the editor and the overworld), `data-pending` (the timing
read in progress), and in the map editor `data-map`, `data-mapsize`, `data-tool`, `data-level`,
`data-props`, `data-areas`, `data-dirty`, `data-buildings`, `data-build`, `data-draft`,
`data-selection`, `data-walker`, `data-clip` (the clip the walker plays), `data-zones`, `data-links`, `data-roamers`, `data-roaming`,
`data-pool`, `data-rooms` (a building's inside and outside while it's designed), `data-status`,
`data-assets`, `data-folder`, `data-shown`, `data-dropped`, `data-models`, `data-requests`, `data-chunked`,
`data-loading`, `data-squares` (the ground's squares held / in the map), `data-world`,
`data-pieces`, on the main menu `data-continue`, `data-options`, `data-confirmnew` and
`data-keptoptions`, in the editor `data-welcome`, `data-start` and `data-startfacing` (where new games start),
`data-startmark` (where it's marked on the map open), `data-startpick` and `data-worldstart`,
and the places of the buttons the checks press (`data-ui-*`) on `<body>`;
`view:x,z,distance,yaw,pitch` points the editor's camera and `point:x,y,z` reports where a
world point is on the screen (`data-point`): that's what the checks drive. `act:CLIP` has the walker play one of its clips once (`pickup`, `kick`, `throw`), held still till it's over.

## Checks and deployment

Every pull request and push to `main` runs `.github/workflows/checks.yml` on GitHub: the
tests, clippy with warnings as errors on every target, tests included
(`cargo clippy --workspace --all-targets -- -D warnings`), `content check`, the site built by
`tools/cloudflare-build.sh`, a check that the site holds nothing from `temporary/`, a scan
for other games' brand names (`tools/check-names.py`; the names are kept as hashes in
`tools/forbidden-names.sha256`, so they never appear in the repository),
and, on pull requests, a `Signed-off-by` line on every commit (`tools/check-signoff.sh`).
Nothing is deployed there and no secret is used, so pull requests from forks are safe.
Rust is pinned in `rust-toolchain.toml` (rustup installs that version on the first `cargo`
run), so clippy run locally is the one CI runs: moving to a newer Rust is a change of its
own, with the lints it brings fixed in the same pull request.

Cloudflare Pages deploys the site through its Git integration: framework "None", build
command `bash tools/cloudflare-build.sh` (it installs Rust and Trunk when missing), output
directory `build/dist`, production branch `main`; the repository's other branches get
preview addresses.
