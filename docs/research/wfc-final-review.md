# WFC engine goal: final review

Dated 2026-12-12. Card "Final review of the WFC engine goal" (design card 16 of `Knowledge/WFC engine design`, the goal "Map-building WFC engine in the editor"). Per-card section by Mira Proof (reviewer). Labels: **[F]** read in the code, the commit or the card named, **[I]** a judgment of this review, **[?]** not confirmed. Independence: Mira Proof built none of the goal's cards, but reviewed the auto-detail card (F-230) and its session; that row is marked. This section runs none of the design's section 9 checks: those, the runtime call-path proof, the native-versus-wasm golden and the decisions D1 to D3 are other items of this card and are added below by their holders.

## Question

Does what the WFC goal shipped do what the design note asked, for all three layers the user chose, on square cells and slabs, for terrain and buildings, solved only in the editor and baked into the map JSON? Each build card is checked against its own acceptance text and against the design note.

## The user's four answers

1. **All three layers:** volumes, curves (strokes) and auto-detail, on one shared solver.
2. **Square cells and slabs:** the existing grid, no irregular grid (Townscaper's irregular quads dropped).
3. **Terrain and buildings:** the engine serves both outdoor ground and buildings.
4. **Editor-only solving baked into the map JSON:** the editor solves; the map stores the result; the game only reads it.

## Answer in one paragraph

Every build card of the goal is merged and every one meets its own acceptance: **8 board cards, covering design cards 1 to 12, 14 and 15, pass; 5 of them pass with a gap**. No row fails. The gaps are follow-ups their own reviewers named and left uncarded, still true at HEAD `486fac6`: the volume kit has placeholder box meshes, no shipped recipe and no data form for global constraints; the detail layer has no fuzz spec or golden case and is not re-laid by Build, Dig, Ground or terrain edits; curves report no solver steps, so their p99 limit is 0; one stale doc line about `floor_wfc.py`; whole-set floor lays above about 150×150 cells hit the step budget; and the design note's section 7 still says "format 3" where the shipped formats are 4 and 5. Design card 13 (terrain shapes as modules, F-232) is not built: the user chose D1 = procedural, so it is not needed; design card 16 is this card. Against the four answers: all three layers ship on one solver (answer 1), on cells and slabs with a dual grid of half-cell lattice nodes (2), floors, strokes and their ground side effects cover terrain while blocks, building floors and railings cover buildings, though terrain *shapes* stay procedural (D1) (3), and every card's review read that the game draws the bake and never solves (4), which item `st_d38ef745` proves on the play path.

## Cards, commits and acceptance

The design note's 16 build cards map to 9 board cards (GOAL PLAN and GOAL PLAN REVISED notes on the goal card). Commits are on `main`, all dated 2026-12-12.

| Board card | Design cards | Commit | Size |
| --- | --- | --- | --- |
| E-358 Baked floors and railings for buildings | 1 | `54befd9` | 22 files, +1192 −102 |
| F-226 Shared WFC solver core with global constraints | 2, 5 | `2987a72` | 18 files, +3587 |
| F-227 Module and socket format with bake format v3 | 3, 7 | `134f1a5` | 37 files, +5183 −33 |
| E-359 Floors and railings on the shared solver | 4, 6, 8 | `dbc756f` | 30 files, +3636 −486 |
| F-228 Volume layer with block editor tools | 9 | `adda19a` | 134 files, +3908 −46 |
| F-229 Curves layer with stroke tools | 10 | `f211366` | 63 files, +4225 −107 |
| F-230 Auto-detail layer with railings as first pass | 11 | `b9a3323` | 32 files, +3911 −181 |
| F-231 Solve feedback, fuzz harness and WFC docs | 12, 14, 15 | `486fac6` | 30 files, +3639 −153 |
| F-232 Terrain shapes as WFC modules | 13 | none (To do, no breakdown) | |
| E-360 Final review (this card) | 16 | | |

Acceptance texts, as written on each board card (shortened only where marked "…"):

- **E-358:** no `floors::lay` or `railings::collapse` call at mesh time; every committed map loads with an identical mesh before and after (pixel or vertex-hash check); unknown format versions are refused; floorcheck, mapcheck and worldcheck pass; docs/maps.md says the game never solves at runtime.
- **F-226:** brute-force oracle tests (section 9.1) pass on thousands of random small instances for the solver and for each constraint (soundness and completeness); same seed gives the same output; no float in any decision path (grep test or lint); entropy sums do not overflow at the validator's limits (65,535 weight and 4,096 variants); connectivity tested with window summaries; a doc comment lists the determinism rules.
- **F-227:** identity tests (four turns, two mirrors, vertical faces, signs and rotation indices); the worked example gives 4 variants of weight 420 for `wall_outer_corner` and 4 of weight 210 for `wall_run`, and the corner's east face mates with the run's west face; a unit test pins the 55 and 70 class counts; a deliberately broken module set is rejected with a precise message; dead-variant and plain-coverage checks report what a kit lacks; a module record order independent of `read_dir`; maps without the new lists load unchanged and re-save as before; format 3 saves and loads byte-stable with sorted sparse records; a later format is refused; a stale module id is a validator error and a render fallback, not a crash; author-facing docs page for the module format.
- **E-359:** existing tests pass or are re-baselined with a reviewed golden diff; floorcheck extended to several seeds and a reported contradiction; an impossible tile set reports a conflict and the editor shows it; floors of committed maps stay as baked; cells outside a window are byte-identical across thousands of fuzzed edits; the same edit and seed give the same result; a forced failure keeps the previous bake and reports the cells; an undo restores the previous bake exactly; a report with measured timings replaces the 16 ms and 100 ms targets and sets default budgets; native and wasm outputs of the golden case match and a mismatch fails both checks; the player-build size delta is recorded for D3.
- **F-228:** painting and removing blocks never fails on socket constraints (random tagged rings) and never changes cells outside the window; with the starter kit's global constraints off a paint or remove always commits; if a kit turns on min counts or connectivity, a failure grows the window and then follows the failure policy; a house of blocks gets walls, corners, roof and stairs from the kit; it saves and reloads identically and the game renders the baked result without solving; a one-block edit touches only records in its window in the saved diff; one undo step per click or drag; walkability agrees with `WorldMap::unreached_floors` on committed maps; existing map checks pass.
- **F-229:** drawing, editing and deleting a stroke re-solves and re-bakes only its window; deleting restores the ground; the same stroke and seed give the same result; a path between named anchors is connected or the stroke reports why not; sockets mate strictly along the chain; a river stroke follows the existing water rules; side effects go through existing systems and undo in one step; the game loads the baked result without solving; checks pass; the docs say strokes are snapped to cells and will not feel gridless (R8).
- **F-230:** detail follows edits to volumes and strokes within their dilated windows; a new piece type appears only where its tags match; a detail re-roll leaves walls and strokes untouched; railings on committed maps come out as before (golden); results are deterministic for a seed; baked into `modules`; checks pass.
- **F-231:** a deliberately broken kit shows a readable message naming the cells and constraint and leaves the map unchanged; hand-pinned cells survive any re-solve; the harness fails on an injected propagator bug and on a threshold breach, and its runtime stays within the project's check time; existing checks keep passing (cargo test --workspace, floorcheck, levelcheck, mapcheck, worldcheck, rampcheck); a contributor can add a module and a stroke style from the docs alone.
- **F-232:** the D1 decision is recorded in the design note; if modules are chosen, terrain variants are solved and baked like the volume layer, with no regressions in rampcheck, undercheck and levelcheck.

## Verdict per card

How each row was judged: the card's own final review (who ran what, read on the card), then the design note's text for that design card, then a spot check at HEAD `486fac6` of every follow-up the card's reviewer left open. "Pass with gap" means the card's acceptance holds and something the design note asks for, or a follow-up its reviewer named, is still missing at HEAD.

| # | Card | Verdict | Evidence (card review) | Gap at HEAD |
| --- | --- | --- | --- | --- |
| 1 | E-358 (design 1) | **pass** | Reviewer extracted HEAD `9ef11d0` and matched the pinned vertex digests (`route_1 0x9649647e140f89c6`, `test_meadow 0x3af14fb67f2373c8`, `railed_house 0xd1f32ae01c12e07f`) on a fixture that really solves; format above the max refused in `Content::add` and `validate`; mapcheck and worldcheck "all good"; floorcheck's new lines pass (its other failures also fail at HEAD); bake-maps idempotent; two regressions sent back and fixed. | None for the card. *Side note:* `buildings.rs:794` names the solvers only in a doc comment. The route_1 railings content-check problem predates the goal and waits on the user's PR #2. |
| 2 | F-226 (design 2, 5) | **pass** | Reviewer ran `cargo test -p engine-world` (182 passed), the oracle at 3,000 cases per class and 30,000 on request, their own mutation (Connected ignoring summary links: caught), `tools/wfc_log_table.py` matching the committed table, workspace build, `cargo doc`. Overflow test at 4,096 × 65,535×840. Grep test bans float, hash maps and clocks in 13 decision files. | None. Deviations recorded on the card and in `Knowledge/WFC solver core shipped`: fixed cells are root pins, not a propagator; Connected has no articulation forcing (E-359's benchmark found it not needed). |
| 3 | F-227 (design 3, 7) | **pass with gap** | Approved **by reading only**: the reviewer had no shell and the room's gate logs were stale. Identity, worked-example (4×420, 4×210), 55/70 brute-force recount, broken-set messages, `read_dir`-independent order, stale-id fallback and docs read and found present. The workspace tests that cover it were run green by later cards' reviewers (E-359: 560 passed; F-230: 670 passed). Visual test map present (`content/data/maps/module_kit.json`). | (a) Shipped format is **4** (modules) and **5** (`under`, anchors), not the design's "format 3" (`MAP_FORMAT = CURVE_FORMAT`, `WFC_FORMAT = 4`, `model.rs:2276-2286`); `docs/maps.md` says so, but the design note's section 7 still says "gated by format 3". (b) `dead_variants` (`module.rs:722`) stores every variant's mates per face: about 800 MB at the 4,096-variant ceiling. (c) Rename and delete of module ids unresolved (F-227 research note). |
| 4 | E-359 (design 4, 6, 8) | **pass with gap** | Reviewer re-ran everything: `cargo test --workspace` 560 passed, 0 failed; clippy clean; floorcheck 36 ok on several seeds and the `odd` contradiction set; goldencheck all good and both checks fail on a planted fixture; their own mutation (ring pins dropped) caught by the fuzz test; one `Dice` left; rule-breaking fallbacks gone; benchmark report `docs/research/wfc-benchmark.md` with measured tables (16 ms kept, 100 ms revised to 130 ms at 32×32×4, `Budgets::DEFAULT` 100k/1k/2); D3 delta recorded (about 205 KB raw, 70 KB gzip). | (a) Whole-set lays (`floors::lay`, "Lay it again", building floors) stop at the step budget above about 150×150 cells; no committed map is that large (largest 64×256). (b) `tools/blender/requests.md:1200` still says "`floor_wfc.py`: the engine's, in plain Python". (c) The floors window test hard-codes r 8 while `floors::GROWTH` r_max is 12; `wfcbench:` panics the page on a malformed command (developer hook). (d) `Solver::pick` scans every node (O(n²)); a priority-queue card was proposed and not filed. *2026-12-13: (a) and (d) closed by E-364 (gap 5 below; measured in `docs/research/wfc-benchmark.md`, section "Re-measured 2026-12-13").* |
| 5 | F-228 (design 9) | **pass with gap** | Approved **by reading only** (no shell); tests read and found present: random tagged rings never fail on sockets, always-commit with the starter kit, growth then D2 with a min-count kit made in code, the house test, one-block diff, by-hand pin; `blockcheck` log all good (one undo step, byte-for-byte undo and reopen); `walkability_agrees_with_unreached_floors` on every committed map; mapcheck, levelcheck, worldcheck, floorcheck logs all good. Workspace tests were run green by later reviewers. | (a) Kit meshes are placeholder boxes (`content/assets/models/block_*.glb`). (b) No recipe ships, though the design (section 3) and the card scope ask for recipes as data; there is no `recipes` collection under `content/data`. (c) Global constraints (min count, connectivity) have no data form, so the grow-then-D2 path is proven only with a kit built in code. (d) `tools/blockcheck.mjs:182` passes "the saved map passes the content check" on any exit code (`run.status !== null`), relying on a `block_test` filter. |
| 6 | F-229 (design 10) | **pass** | Reviewer re-read the code and the room's outputs after a seed-header fix: window-only relay, delete restores ground, same seed same pieces, anchor gap named and marked, strict sockets (brute force), river dug flat and wet, one undo step through `WorldMap::dig`, `wfcsolves 0` at play, `editor.md:132` states R8; workspace tests green (world 260, game 185, content 82), curvecheck and mapcheck all good. | None for the card. *Note:* curves report no solver steps, which shows up as a harness gap in row 8. Volume edits do not re-lay strokes, but the stroke layer reads no blocks (`stroke_layer.rs`), so the design's "a volume edit marks curves dirty" has nothing to do today. |
| 7 | F-230 (design 11) *reviewed by Mira Proof* | **pass with gap** | Reviewer ran `cargo test --workspace` (670 passed, 0 failed), `clippy --workspace -D warnings` clean, a fresh `trunk build --release` and 17 browser checks all good; tilecheck, zonecheck and watercheck fail the same at HEAD; one item sent back (by-hand pieces moved by a relay) and fixed with `pieces_put_by_hand_stay_as_they_are`. Railings golden unchanged. | (a) Build, Dig, Ground and terrain edits don't re-lay detail, though cell and cliff slots read buildings, ground and terrain: the design's "dirty propagation" (section 4) holds for blocks and strokes only (`relay_detail` is called from `blocks.rs:318`, `blocks.rs:372`, `solve.rs:213` and `stroke_edit.rs:114`/`:151`, never from `dig.rs` or `build.rs`). (b) A Blocks drag re-solves detail from the drag's start on each step (cost only). (c) `crates/world/tests/railings_golden.rs:5` still says "today `railings::one_style`; the auto-detail layer once…". |
| 8 | F-231 (design 12, 14, 15) | **pass with gap** | Reviewer ran `cargo test --workspace` green (game 192, world lib 278, `wfc_fuzz` 5 in 7.3 s, `walk_oracle` 2, golden 3, content 82); planted a propagator bug (caught: `volume_starter: 11032 invalid`) and a lowered p99 (caught); `wfccheck` all good in 30 s with native = wasm on 5 golden cases; floorcheck, levelcheck, mapcheck, worldcheck, rampcheck reported all good; the module guide was dry-run four times until a contributor could follow it to green. | (a) The detail layer has no fuzz spec and no golden case (`wfc_thresholds.json` has `volume_*` and `curves_styles` only; `wfc_golden.json` has floors, `volume` and `curves` cases). (b) *Closed by E-363 (see Changes):* `curves_styles` had `max_p99_steps: 0` because `stroke_layer::relay` reported no steps; it now returns them, the harness records them and the limits are 63 and 6,075. (c) `WFC_GOLDEN_WRITE` only fills empty cases. (d) `/target/` is not in `.gitignore` (an 8.4 GB build folder nearly reached the project). (e) Design section 9.6's `undercheck` was not in the card's check list (run by item `st_eea79f6e` here). |
| 9 | F-232 (design 13) | **not built** (conditional) | To do, no breakdown, no runs. Its acceptance starts with "the D1 decision is recorded in the design note". | None: D1 was taken as procedural (Decisions below), so the card is not needed; it was never a dependency of this card. |
| 10 | E-360 (design 16) | this review | | |

## Against the design note as a whole

- **One solver, three layers [F].** `crates/world/src/wfc/` is the only search; floors, railings (now detail records), volumes, strokes and detail all build `Problem`s on it, and the duplicate `Dice` and the rule-breaking fallbacks are gone (E-359 review). Python's `floor_wfc.py` is a rules checker with a preview layout.
- **Determinism [F].** Integer weights, committed log table, sorted variant order, grep tests against float, hash maps and clocks (F-226); golden cases equal natively and in the built site (E-359, F-231). The proof on this card is item `st_6232c5cc`.
- **Local re-solve [F].** Window, pinned ring, summaries, growth, atomic commit and one undo step exist for floors (E-359), blocks (F-228), strokes (F-229) and detail (F-230); outside-window byte identity is fuzzed (E-359, F-231).
- **Baked, never solved in play [F, from the card reviews].** Each card's reviewer read the play path and found no solver call (grep tests in `buildings.rs`, `laid.rs` `drawing_and_reading_a_map_never_solve`, `wfcsolves 0` in floorcheck and curvecheck). The full call-path table is item `st_d38ef745`.
- **Deviations from the note, all recorded by their cards [I: acceptable].** Format 4 and 5 instead of 3; fixed cells as root pins; Connected without articulation forcing; the 100 ms target revised to 130 ms for the largest window; railings stored as detail `modules` records rather than `Floor.railings` (format 3 maps migrate on save).

## Gaps for new cards

Filed by item `st_ecfdaf00` as E-362, E-363, B-40, F-235, E-364, E-365, E-366 and B-41 (table in the Overall verdict). Each names the row that found it.

1. **Detail layer in the fuzz harness and the golden** (row 8a): a `detail_*` spec in `wfc_thresholds.json` and a detail case in `wfc_golden.json`, both in `wfccheck`. *Closed by F-231's follow-up card "Detail layer in the WFC fuzz harness and golden", see Changes.*
2. **Curves report solver steps** (row 8b): `stroke_layer::relay` returns steps, and `curves_styles` gets a measured `max_p99_steps` above 0. *Closed by E-363, see Changes.*
3. **Detail re-laid by Build, Dig, Ground and terrain edits** (row 7a), or the docs say it is not.
4. **Volume kit: real meshes, a first recipe, global constraints as data** (row 5a to 5c); can be three cards.
5. **Step budget grows with whole-set lays, and `pick` without the full scan** (row 4a, 4d). *2026-12-13, E-364: done. `pick` pops a lazy heap with the same key (same picks, golden unchanged) and `floors::lay` uses `Budgets::for_cells`; a 256×256 flagstones lay completes in about 0.17 s on both targets, and a 32×32×4 window is back under 100 ms. Numbers: `docs/research/wfc-benchmark.md`, section "Re-measured 2026-12-13".*
6. **Small doc and test fixes** (rows 3a, 4b, 4c, 5d, 7c, 8c, 8d): the design note's section 7 format numbers, `requests.md:1200`, the floors window test's r, `blockcheck.mjs:182`, the `railings_golden.rs` header, `WFC_GOLDEN_WRITE` overwrite, `/target/` in `.gitignore`. One sweep-sized card.
7. **`dead_variants` memory at the variant ceiling, and module id rename or delete** (row 3b, 3c).
8. **Test hooks never solve while playing** (call paths, section 4): `stroke:` and `solve:` (and any other `editor_mut` command that edits the map) do nothing when the editor is playing, and a game test opens a map with `new_play`, sends both commands and asserts `solves::wfc()` and `solves::so_far()` unchanged.

## The game never solves at runtime (call paths)

Item `st_d38ef745`, by Torque (built none of the goal's cards). Read at HEAD `486fac6`, from the solver's entry points up to the game's frame loop, not only a grep. **Verdict: pass with one gap [F].** No player action reaches a solver: map load, the overworld's frame and the menu's backdrop draw what the map file holds. Two kinds of path still reach the solver in the player build, neither through play: (1) the `wfcgolden` and `wfcbench` test hooks, by design, for the native-versus-wasm golden; (2) the `stroke:` and `solve:` test hooks also reach the overworld's map, because `editor_mut` returns the editor while it is playing and neither command checks `playing()` (gap 8 below).

**D3 [F].** No Cargo feature exists: no `[features]` table in any `Cargo.toml` and no `cfg(feature` in `crates/`. "Feature on and off" has one configuration only: the solver and its facades are compiled into the player wasm (about 205 KB raw, 70 KB gzip, `docs/research/wfc-benchmark.md` finding 8), and what keeps it from running is the call graph below, not the linker. Whether that is the decision taken is item `st_cc0d794f`'s.

**1. Where the solver starts [F].** Every solve makes a `Solver`, which counts itself (`world::solves::WFC`); floors and railings also count in `solves::FLOORS` and `RAILINGS`.

| Entry (crates/world/src) | Line | Reached from (non-test) |
| --- | --- | --- |
| `wfc::solve`, `Solver::new` (counts `WFC`) | `wfc/solver.rs:233`, `:241` | everything below |
| `wfc::local::resolve` (window re-solve) | `wfc/local.rs:206` | `floors::relay_window`, `stroke_layer::relay`, `detail_layer::relay` |
| `floors::lay`, `floors::relay_window` (count `FLOORS`) | `floors.rs:177`, `:211` | `floors::floor_laid :364` ← `bake::bake_building_with :222`; `golden::lay :98`; game `mapedit/build.rs:745`, `:800`, `mapedit/floors.rs:487`, `:534` |
| `railings::one_style` (counts `RAILINGS`), `railings::assemble` | `railings.rs:210`, `:153` | `bake::railed_with :143` ← `bake_building_with :222`; `assemble` from tests only |
| `bake::bake_building_with`, `bake_buildings_with` | `bake.rs:222`, `:269` | game `mapedit/build.rs:377` (`bake_draft`), `mapedit.rs:1207` (`bake_opened`); `detail_layer::reroll :283`; `bin/bake-maps.rs:26` (offline tool, its own binary) |
| `detail_rules::Group::solve` | `detail_rules.rs:338` | `railings::one_style :236`, `detail_layer::reroll :249` |
| `detail_layer::relay`, `reroll` | `detail_layer.rs:151`, `:235` | game `mapedit/detail.rs:23`, `:48`, `mapedit/solve.rs:223` |
| `volume::solve_whole` | `volume.rs:192` | `golden::lay_with :58`; tests |
| `volume::window::solve_window`, `relay`, `reroll` | `volume/window.rs:220`, `:355`, `:367` | game `mapedit/blocks.rs:303`, `:360`; `wfc_fuzz` |
| `stroke_layer::lay`, `relay`, `reroll` | `stroke_layer.rs:357`, `:380`, `:443` | `golden::lay_with :74`; game `mapedit/solve.rs:161`, `mapedit/stroke_edit.rs:137`; `wfc_fuzz` |
| `golden::answer_with`, `wfc_bench::answer` | `golden.rs:84`, `wfc_bench.rs:153` | game `app.rs:1035`, `:1038` (test hooks) |
| `wfc_fuzz`, `kit.rs` solves | `wfc_fuzz.rs:343`, `kit.rs:366` | tests only (`kit.rs` inside `#[cfg(test)]` from line 140; `wfc_fuzz` from `tests/wfc_fuzz.rs`) |

`volume::window::unfit` (`volume/window.rs:244`) and `stroke_layer::unfit` (`stroke_layer.rs:412`) only compare the laid pieces with the kit; they make no `Solver`. `crates/content` depends on serde only and `crates/render` on no engine crate, so neither can call the solver.

**2. Map load and drawing [F].** `WorldMap::from_record` and `from_chunks` (`world/src/lib.rs:225-262`) copy `modules`, `wfc`, `blocks`, `strokes` and `under` from the record as they are; the only change is `content::railings_from_modules` (`content/src/building.rs:185`), which moves detail records that sit on a building floor onto `Floor.railings`, and `records()` (`lib.rs:282-286`) moves them back on save. `buildings::build` (`buildings.rs:363-394`) uses `bake::floor_cells`, `railed_edges`, `pieces` and `plain_edges` (`bake.rs:26`, `:38`, `:110`, `:128`), which read the building and its kept pieces and call no solver. `laid::modules_region` (`laid.rs:119`) draws `map.modules`. Guards already in the code: `laid.rs:426` `drawing_and_reading_a_map_never_solve` (greps `laid.rs`, `lib.rs`, `mesh.rs` and the game's `stream.rs`, `models.rs`, `walk.rs` for `wfc::`, `kit::`, `Problem::`, `.solve(`), `buildings.rs:800` (no solver name in the mesher), `mapedit/build.rs:1603` `only_the_map_editor_lays`, and `tests/building_meshes.rs:107` (`solves::so_far` unchanged while every committed map's buildings are meshed).

**3. The play path in the game [F].** The overworld is the map editor in play mode: `app.rs:592` and `:612` make `MapEditor::new_play` (`mapedit.rs:989`), which sets `play = true` right after `MapEditor::new` (`mapedit.rs:831`). `new` opens a plain map without `after_load`, and a chunked map only starts loading (`mapedit.rs:1149-1157`), so the first `after_load` runs from `poll_loading` with `play` already true. Each overworld frame is `play_ui` (`mapedit.rs:1845`): `begin_frame` (`:1807`: walk, tick, actors, story, timeline, `sync`, `poll_loading`), `play_input` (camera only), `frame` (`:3403`), `end_frame` (`:1822`), and the `solves`/`wfcsolves` hooks (`:1861-1863`). On that path:

| Call on the play path | Line | Why it does not solve in play |
| --- | --- | --- |
| `bake_opened` ← `after_load` / `after_switch` | `mapedit.rs:1252`, `:1295` → `:1198` | returns at `if self.play` (`:1199`) |
| `mark_unfit` ← `after_load` / `after_switch` | `mapedit.rs:1254`, `:1297` → `mapedit/solve.rs:115` | returns at `if self.play` (`solve.rs:120`), and makes no `Solver` anyway |
| `bake_draft` ← `sync` | `mapedit/stream.rs:1006` → `mapedit/build.rs:368` | returns while `draft` is `None`; a draft is only made by the editor's building design (`build.rs:290`) |
| tool input (blocks, strokes, build, floors) | `mapedit.rs:3172` → `tool_input :3200` | called from the editor's `ui` (`mapedit.rs:1922`, `app.rs:1562`), never from `play_ui` (`app.rs:1606`) |
| editor panels (Solve, Blocks, Detail re-roll, floors, design) | `mapedit.rs:2337`, `:2496`, `:2589` | drawn by the editor's `ui` only |
| `MapEditor::new_backdrop` (the menu's map) | `mapedit.rs:1869` | same `play = true`; draws through `frame` only |

**4. Test hooks in the player build [F].** `App::commands` (`app.rs:994`) runs every frame once content is loaded (`app.rs:1504`) and reads `<body data-cmd>` (`platform.rs:397`; on the desktop `take_command` returns `None`, `platform.rs:406`, so only the CLI flags feed it there). Nothing in the game sets `data-cmd`; the `tools/*.mjs` checks do. `wfcgolden` and `wfcbench` (`app.rs:1035`, `:1038`) solve on purpose, for `goldencheck`/`wfccheck` and the benchmark. `stroke:` and `solve:` (`app.rs:1118-1126`) go through `editor_mut` (`app.rs:526`), which returns the editor for `Screen::Overworld` too; `stroke_command` (`mapedit/strokes.rs:365`) → `edit_stroke` (`mapedit/stroke_edit.rs:46`) → `relay_style`, and `solve_command` (`mapedit/solve.rs:328`) → `set_layer` (`:191`) → `relay_blocks`/`relay_style`/`detail_layer::relay`, all without a `playing()` check. No player input reaches them, but a page script on the overworld can edit and re-solve the played map.

**5. Runtime evidence [F].** `tools/curvecheck.mjs:387` explores the saved curve map in the built site and requires `wfcsolves 0` and `solves 0:0`; the F-229 and F-231 reviews ran it all good. A scratch probe (every map in `content/data/maps` opened with `new_play` and `new_backdrop` and run headless through `begin_frame` and `frame` until loaded, plus a read and write-back of every map's modules, plus the `stroke:` hook in play) was started in a copy of HEAD outside the work folder; its result was not in when this section was written, so it is not claimed here.

## Section 9 checks, run

Item `st_eea79f6e`, by Bram Ferro. Run at HEAD `486fac6` (work tree clean but for this note) on Windows 11, from a cold build: `CARGO_TARGET_DIR` and the site (`trunk build --release --dist`) outside the work folder, the node checks served from that site through `DIST`. **Verdict: every named check passes, none missing [F]; two are narrower than the design's wording (9.3 for curves and detail, 9.4), already gaps 1 and 2 plus one note below.**

| § | Check | Command | Result |
| --- | --- | --- | --- |
| 9.1 | Brute-force oracle, solver and each global constraint | `cargo test --workspace` (lib `world`, `wfc::tests`) | **pass**: `oracle_tiny`, `oracle_grid`, `oracle_with_propagators`, `oracle_count`, `oracle_max_run`, `oracle_counts_runs_and_others_together`, `oracle_connected` (3,000 random instances each), `oracle_wide` (600), `the_oracle_finds_what_it_should` all ok |
| 9.2 | Same seed same output; another seed differs | same run | **pass**: `wfc::tests::the_same_seed_gives_the_same_output` (also asserts seed 43 differs and pins seed 42's hash), `connected_gives_the_same_answer_for_the_same_seed`, `counts_and_runs_give_the_same_answer_for_the_same_seed`, `stroke_layer::tests::the_same_strokes_and_seed_give_the_same_pieces`, `the_same_seed_lays_the_same_pieces` ok |
| 9.2 | A contradiction is reported, never a rule-breaking result | same run | **pass**: `wfc::tests::failures_say_why`, `wfc::local::tests::a_forced_failure_keeps_the_bake_and_reports_the_window`, `volume::window::tests::a_broken_kit_says_which_cells_and_rule_and_leaves_the_map_as_it_was` ok; the fuzz harness counts `invalid 0` on every spec (below) |
| 9.2 | A window solve leaves outside cells byte-identical | same run | **pass**: `wfc::local::tests::fuzzed_edits_change_only_their_window_and_solve_the_whole`, `windows_with_their_summaries_accept_what_the_whole_does`, `volume::window::tests::a_one_block_edits_saved_diff_is_its_window`, `mapedit::strokes::tests::cells_outside_the_window_stay_byte_identical` ok |
| 9.2 | Undo restores the previous bake exactly | same run | **pass**: `mapedit::blocks::tests::remove_takes_a_block_out_and_undo_puts_it_back`, `mapedit::floors::tests::a_paint_lays_again_only_its_window_and_is_one_undo_step`, `mapedit::strokes::tests::stroke_edits_are_one_undo_step_each`, `mapedit::stroke_edit::tests::a_stroke_edit_is_one_undo_step`, `a_refused_stroke_leaves_no_undo_step` ok |
| 9.2 | Volume window with a random tagged ring always solves on sockets | same run | **pass**: `volume::window::tests::random_tagged_rings_never_fail_on_sockets` ok |
| 9.3 | Fuzz, contradiction rate and p99 steps against committed limits | `node tools/wfccheck.mjs` (runs `cargo test -p engine-world --test wfc_fuzz` with `WFC_FUZZ_REPORT=1`) | **pass**, table below; also `an_injected_solver_bug_fails_the_harness` and `a_threshold_breach_fails_the_harness` ok, so the harness is not vacuous. *Narrower than 9.3:* no detail spec (gap 1) and curves reported no steps, so their p99 limit was 0 (gap 2, closed by E-363: see the table note below) |
| 9.4 | Walkability oracle over every map in `content/data/maps` | `wfccheck` (`--test walk_oracle`, and lib `walkability_agrees_with_unreached_floors`) | **pass**: both tests ok over the 5 committed maps (`block_house`, `east_field`, `module_kit`, `route_1`, `test_meadow`) and 60 random block maps. *Note:* the oracle checks each map as baked against `Connected` used as a predicate; it does not re-solve a volume or stroke layer over each map first, as 9.4's wording has it, and no shipped kit switches `Connected` on yet |
| 9.5 | Golden natively and in the built site | `wfccheck` (`--test golden`, then `tools/goldencheck.mjs`) | **pass**: 5 cases the same native and wasm (flagstones 105 lines, marble 48, impossible 1, block_house 146, yard 61). The byte-for-byte proof and loader order are item `st_6232c5cc`'s |
| 9.6 | `cargo test --workspace` | `cargo test --workspace --no-fail-fast` | **pass**: 694 passed, 0 failed, 13 ignored (content lib 82 + integration 29, core 17, game 192 with 10 ignored, render 64, world lib 278 with 2 ignored, world integration 32 with `wfc_bench` ignored); `EXIT 0` |
| 9.6 | `floorcheck` | `node tools/floorcheck.mjs` | **pass**: 36 ok, 0 FAIL, `all good` (101 s); includes "laid again on four more seeds: every one fitting" and the game drawing both test maps with `solves 0:0` |
| 9.6 | `levelcheck` | `node tools/levelcheck.mjs` | **pass**: 15 ok, 0 FAIL, `all good` (56 s) |
| 9.6 | `mapcheck` | `node tools/mapcheck.mjs` | **pass**: 13 ok, 0 FAIL, `all good` (38 s) |
| 9.6 | `worldcheck` | `node tools/worldcheck.mjs` | **pass**: 23 ok, 0 FAIL, `all good` (37 s) |
| 9.6 | `rampcheck` | `node tools/rampcheck.mjs` | **pass**: 38 ok, 0 FAIL, `all good` (109 s) |
| 9.6 | `undercheck` | `node tools/undercheck.mjs` | **pass**: 28 ok, 0 FAIL, `all good` (51 s) |
| 12/14 | `wfccheck` (the new one) | `node tools/wfccheck.mjs` | **pass**: 11 ok, 0 FAIL, `all good` (114 s, 78 s of it building the tests) |

The browser checks were each run once; none needed a rerun.

**Fuzz table** (`wfccheck`, limits in `crates/world/tests/fixtures/wfc_thresholds.json`, SHA-256 `43b7962f…64ab39b`):

```text
ok   fuzz harness within its committed limits (8.7 s)
     volume_starter   edits   674  laid   674  unsolved    0 (  0‰)  refused    0 (  0‰)  p50    219  p99    425  max    486  total    155551  invalid 0
     volume_random    edits   547  laid   547  unsolved    0 (  0‰)  refused    0 (  0‰)  p50    256  p99    512  max    580  total    143819  invalid 0
     volume_count     edits   408  laid   404  unsolved    4 ( 10‰)  refused    0 (  0‰)  p50    200  p99    395  max    488  total     85407  invalid 0
     curves_styles    edits   600  laid   468  unsolved    0 (  0‰)  refused  132 (220‰)  p50      0  p99      0  max      0  total         0  invalid 0
     fuzz: 8.4 s
```

*As run at `486fac6`.* The `curves_styles` row shows the zeros that gap 2 named. E-363 changed it: the same 600 edits now give `p50 8  p99 50  max 74  total 4860` (laid 468, refused 132, invalid 0), against limits of p99 63 and total 6,075; the refused edits push no step sample, since they never reach the solver. The volume rows and the limits below are as run.

Against the limits: `volume_starter` p99 425 ≤ 532, unsolved 0 ≤ 0; `volume_random` p99 512 ≤ 640, 0 ≤ 0; `volume_count` p99 395 ≤ 494, unsolved 10‰ ≤ 11‰ (explicit conflicts, map kept); `curves_styles` refused 220‰ ≤ 242‰, p99 0 ≤ 0 (at `486fac6`; since E-363 p99 50 ≤ 63).

**`wfccheck` output tail:**

```text
ok   walkability oracle against the solver's connectivity (0.3 s)
ok   walkability against a walk of its own (0.4 s)
ok   golden cases laid natively as pinned (0.3 s)
ok   golden cases laid in WebAssembly as pinned (25.7 s)
     ok   flagstones: laid in WebAssembly as pinned (105 lines): 105 lines, the same
     ok   marble: laid in WebAssembly as pinned (48 lines): 48 lines, the same
     ok   impossible: laid in WebAssembly as pinned (1 lines): 1 lines, the same
     ok   block_house: laid in WebAssembly as pinned (146 lines): 146 lines, the same
     ok   yard: laid in WebAssembly as pinned (61 lines): 61 lines, the same
all good
```

**Other output tails:**

```text
floorcheck  ok   the game on floor_test: its building drawn, no floor laid nor railing put together: 1 buildings, solves 0:0
            ok   the game on floor_raw: its building drawn, no floor laid nor railing put together: 1 buildings, solves 0:0
            all good
levelcheck  ok   saved: raised and sunk where the pointer was, nowhere else: 16 rows
            all good
mapcheck    ok   saved: dirty = 0
            fps 59 worst frame 35.4 ms
            all good
worldcheck  ok     the meadow around it: around = test_meadow
            fps 61 worst frame 36.2 ms
            all good
rampcheck   ok     with the stairs along it: along mud_slide@13,3x1, The ramp there is gone, with what lay along it: its cells are on another level now
            all good
undercheck  ok   opened again: the same ramps and hollows: 2 ramps, 15 hollows
            all good
cargo test  test result: ok. 5 passed; 0 failed (wfc_fuzz, 8.42 s) ... EXIT 0
```

## Determinism, native and in the built site

Item `st_6232c5cc`, by Bram Ferro. Run at HEAD `486fac6` against the same release site as the section above (`trunk build --release`, served through `DIST`, headless Chrome through `tools/cdp.mjs` on port 9535). **Verdict: pass [F]. The golden cases' answers are byte-identical natively and in WebAssembly, and both loaders give the solver the same records in the same order. No mismatch, so no new card.**

**Golden file.** `crates/world/tests/fixtures/wfc_golden.json`, SHA-256 `ef88f1ddc8cde9ad92d66499ea19d90f4d940a9401ab281e2e3d8e41c3ab64ad`. Five cases: `flagstones`, `marble` and `impossible` (floors), `block_house` (volume) and `yard` (curves).

**1. The pinned checks.** `cargo test -p engine-world --test golden` gives `the_golden_cases_lay_as_pinned`, `the_pinned_layers_are_valid` and `the_pinned_floors_fit` ok (3 passed, 0 failed). `node tools/goldencheck.mjs` (inside `wfccheck`, above) gives each case "laid in WebAssembly as pinned … the same". Each of the two compares its target with the fixture's `expected` lines.

**2. Byte for byte, with no fixture in between.** The native answers were dumped with a throwaway test, deleted after the run, which called `world::golden::answer_with(serde_json::to_string(case), disk content)`. That is the same function the game's `wfcgolden:` command calls (`app.rs:1035`). The site's raw `document.body.dataset.wfcgolden` answers were dumped with a room script built on `cdp.mjs` in the `goldencheck` style. Then the two answer streams were compared with `cmp`:

| case | native bytes | wasm bytes | equal | lines = `expected` |
| --- | --- | --- | --- | --- |
| flagstones | 1335 | 1335 | yes | 105, yes |
| marble | 590 | 590 | yes | 48, yes |
| impossible | 24 | 24 | yes | 1, yes |
| block_house | 3930 | 3930 | yes | 146, yes |
| yard | 1408 | 1408 | yes | 61, yes |

```text
native answers sha256 59211f4e85be4f4a1603fbcfbf72615f42c972d17e23d4719fcd598086171228
wasm   answers sha256 59211f4e85be4f4a1603fbcfbf72615f42c972d17e23d4719fcd598086171228
cmp golden-native-answers.txt golden-wasm-answers.txt -> identical
```

*Aside:* the request texts differ in three floors cases, where serde writes `"weight":2.0` and JavaScript writes `"weight":2`. They parse to the same JSON value, and the answers are the same anyway.

**3. Loader order (design finding 6, open until now).** `disk::read_space` sorts file names inside `read_dir`, and both `disk::load` and `from_bundles` end with `Content::sort` (every collection by its key, with modules and recipes by id). The existing test `module::tests::modules_are_in_id_order_whatever_order_they_came_in` covered modules added in shuffled orders in memory only, not the real loaders. New test `crates/content/tests/loader_order.rs`, `disk_and_bundle_load_the_same_records_in_id_order`: it loads `content/` with `disk::load` (`read_dir`), then from a bundle of the same files in file order, reversed and shuffled (`serde_json` keeps an object's order, so the shuffle reaches the loader). It asserts that every collection's id order and every record's text are the same, and that modules are in id order. The comparison covers the game's own space only: `disk::load` also reads the author's local `temporary/`, so those placeholder records are left out on the disk side, as `space_texts` already does. Result: `cargo test -p engine-content --test loader_order` passes (1 passed), with an empty `temporary/` and also in a scratch copy of HEAD holding the project's placeholder records in `temporary/data`. I checked that it isn't vacuous by removing `content.sort()` from `from_bundles`: the test failed with "bundle in order: another order than the disk's" (both with an empty `temporary/` and in the scratch copy with the placeholders present), and `lib.rs` was restored each time.

## Decisions D1, D2 and D3, as taken

Item `st_cc0d794f`, by Mira Proof. D1 and D3 were only recommendations in the design note until the user answered on the card (question `q_760fceff`: "D1. a, D3. a"); D2 was written and built by F-231 and checked here.

- **D1, terrain shapes: procedural (taken by the user).** Cliffs, ramps, holes and dug walls stay procedural geometry; the solver lays pieces for blocks, strokes and detail only. The code agrees: `Dual::code` treats terrain as empty and no terrain module exists. The conditional card F-232 should be closed unused (director's call); it was never a dependency of this review.
- **D2, a failed solve in the editor (taken, verified).** Written in `docs/maps.md:288`, `:312`, `:346` and `docs/editor.md:139`. A failure writes nothing, keeps the previous bake, marks the cells unsolved, names the cells and the rule, and offers a re-roll unless the failure is a proof. Forced failures run at `486fac6` (`cargo test -p engine-world --lib`): `a_forced_failure_keeps_the_bake_and_reports_the_window`, `a_kit_with_a_min_count_grows_the_window_then_keeps_the_bake`, `a_broken_kit_says_which_cells_and_rule_and_leaves_the_map_as_it_was`, `a_fence_kit_with_no_post_says_which_rule`: 4 passed, 0 failed, the saved map byte-identical in each. No rule-breaking fallback remains (E-359).
- **D3, the solver in the player build: kept in, no Cargo feature (taken by the user).** Measured cost about 205,133 bytes raw and 70,037 gzip, about 1 % of the download (`docs/research/wfc-port-and-windows.md` section G). A feature would also have switched off floor and railing laying in the web editor. No `Cargo.toml` declares a feature; play stays solver-free by its call graph (section above), and gap 8 closes the last test-hook path.

## Overall verdict

**Pass with gaps.** The WFC goal delivers what the design note and the user's four answers asked: one solver with three layers on cells and slabs, for buildings and outdoor ground, solved in the editor and baked into the map JSON. Every build card meets its own acceptance (8 cards: 3 pass, 5 pass with gap, none fail). The game never solves in play (call paths). Determinism holds natively and in the built site, byte for byte. Every section 9 check passed (`cargo test --workspace` 694 passed, 0 failed; the six node checks and `wfccheck` all good). D1, D2 and D3 are taken. The eight gaps are filed as new cards, none blocking:

| Gap | Card | Kind | Row |
| --- | --- | --- | --- |
| 1 Detail layer in the fuzz harness and golden | E-362 | enhancement | 8a |
| 2 Curves report solver steps | E-363 (closed) | enhancement | 8b |
| 3 Detail re-laid after Build, Dig, Ground and terrain edits | B-40 | bug | 7a |
| 4 Volume kit: real meshes, a recipe, data constraints | F-235 | feature | 5a to 5c |
| 5 Solver scaling for large whole-set lays | E-364 | enhancement | 4a, 4d |
| 6 Doc and test leftovers | E-365 | enhancement | 3a, 4b, 4c, 5d, 7c, 8c, 8d |
| 7 Kit validation memory and module id renames | E-366 | enhancement | 3b, 3c |
| 8 Test hooks never solve while playing | B-41 | bug | call paths |

Row 3a's design-note half (section 7 said "format 3") is corrected by the Changes entry this review added to `Knowledge/WFC engine design`.

## Uncertainties

- Rows 3 and 5 rest on reviews done by reading; the tests they read are now covered by this card's own `cargo test --workspace` run (694 passed), which runs them all.
- The per-card section ran no build or test of its own: those verdicts are the card reviews plus a read of HEAD for each open follow-up; the checks were run by the other items.
- Torque's headless play probe (every map through `new_play` and `new_backdrop`, the `stroke:` hook in play) did not finish and is not claimed; the play-path proof rests on reading, the grep and counter tests and `curvecheck`'s `wfcsolves 0`.
- The walkability oracle checks each committed map as baked; it does not re-solve a layer over each map first.
- Whether the volume layer should one day mark strokes dirty depends on strokes ever reading blocks; today they don't.

## Changes

- 2026-12-12: per-card section (Question, the four answers, cards with commits and acceptance, verdict per card, proposed gap cards), by Mira Proof. The runtime call-path table, section 9 results, the golden proof, the decisions and the overall verdict are added by the card's other items.
- 2026-12-12: runtime call-path section (solver entry points, map load and drawing, the play path, test hooks, D3 has no Cargo feature) and gap 8, by Torque.
- 2026-12-12: section 9 checks run and pasted (oracle, properties, fuzz table against its limits, walkability oracle, `cargo test --workspace`, the six node checks and `wfccheck`), by Bram Ferro.
- 2026-12-12: determinism section (golden file hash, native and wasm answers compared byte for byte, the new loader-order test `crates/content/tests/loader_order.rs`), by Bram Ferro.
- 2026-12-12: decisions section (D1 and D3 taken by the user, D2 verified by forced failures), overall verdict with the eight filed gap cards, uncertainties updated, design note Changes entry added, by Mira Proof.
- 2026-12-13: gap 2 (row 8b) closed by E-363, "Curves layer reports solver steps to the harness". `stroke_layer::lay` and `relay` return `Laid { modules, steps }` and `Report::Unsolved` carries `steps`; `wfc::local::resolve` sums the steps of every window it tried (`spent`). The harness pushes one sample per style re-laid, for laid and unsolved edits and none for refused ones. `curves_styles` now has `max_p99_steps` 63 and `max_total_steps` 6,075 (measured p99 50 and total 4,860, +25 %), and the breach test also fails on a lowered curves limit. Row 8b and the fuzz table note are updated; the stamp is refreshed. The fix is in the working tree of the card's session, so no merge commit is named yet: the stamp uses `f028de9`, the commit it was written on, and the project should re-stamp after the merge. By Wren Inkwell.
- 2026-12-13: gap 1 (row 8a) closed by the card "Detail layer in the WFC fuzz harness and golden". `detail_layer::relay` now returns `steps` (summed from `wfc::local::resolve`, as for curves). The fuzz harness has `detail_edits` (14 maps × 20 block and stroke edits, seed `0x5eed_0005`), measured at p50 46, p99 200, max 215, total 13,687, unsolved 0, refused 19 (68‰), invalid 0, against committed limits of p99 250, total 17,109 and refused 75‰; `Fault::LooseDetail` makes it fail by name. `wfc_golden.json` has a sixth case, `detail_house` (the block house, seed 3, 62 lines), laid the same natively and in the built site. The game ships no detail modules yet, so both bring a small kit of their own; face pieces are left out of the fuzz kit because the relay's dedup by place would merge the four side faces of a block (worth a card when face detail ships). The tester showed a changed pinned line failing both golden parts and lowered limits failing the fuzz part naming `detail_edits`. The tables and counts above stay as run at `486fac6`. The card's session is not merged yet, so the stamp uses `f028de9`; re-stamp after the merge. By Wren Inkwell.

<!-- checked: f028de9 | crates/world/src/detail_layer.rs, crates/world/src/golden.rs, crates/world/tests/golden.rs, tools/wfccheck.mjs, crates/world/src/stroke_layer.rs, crates/world/src/wfc/local.rs, crates/world/src/wfc_fuzz.rs, crates/world/tests/wfc_fuzz.rs, crates/world/tests/fixtures/wfc_thresholds.json -->

<!-- checked: 486fac6 | crates/world/src/wfc/solver.rs, crates/world/src/wfc/local.rs, crates/world/src/floors.rs, crates/world/src/railings.rs, crates/world/src/bake.rs, crates/world/src/detail_rules.rs, crates/world/src/detail_layer.rs, crates/world/src/volume.rs, crates/world/src/volume/window.rs, crates/world/src/volume/window/tests.rs, crates/world/src/stroke_layer.rs, crates/world/src/golden.rs, crates/world/src/wfc_bench.rs, crates/world/src/lib.rs, crates/world/src/laid.rs, crates/world/src/buildings.rs, crates/world/tests/railings_golden.rs, crates/world/tests/fixtures/wfc_thresholds.json, crates/world/tests/fixtures/wfc_golden.json, crates/content/src/building.rs, crates/content/src/model.rs, crates/content/src/module.rs, crates/content/tests/loader_order.rs, crates/game/src/app.rs, crates/game/src/platform.rs, crates/game/src/mapedit.rs, crates/game/src/mapedit/solve.rs, crates/game/src/mapedit/build.rs, crates/game/src/mapedit/blocks.rs, crates/game/src/mapedit/dig.rs, crates/game/src/mapedit/stream.rs, crates/game/src/mapedit/strokes.rs, crates/game/src/mapedit/stroke_edit.rs, tools/blockcheck.mjs, tools/blender/requests.md, docs/maps.md, docs/editor.md, docs/research/wfc-port-and-windows.md, .gitignore -->
