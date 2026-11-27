# Ocean floor painting in the map editor: behaviour and changes

Date: 2026-11-27. First version.

## Question

The card "Ocean floor painting in the map editor" asks that painting a negative elevation (down to -20) under water creates the ocean floor, that the Abyss is a paintable choice shown clearly, and that the floor's terrain follows the usual terrain painting. Given `docs/research/negative-elevation.md` (F-175, now built), what exactly should the editor do, and what is left to change in `crates/game/src/mapedit.rs`?

## Answer in one paragraph

Most of the signed-level plumbing the card lists was already landed by F-175, so the engineer items are smaller than their text says. In the working tree `level`, `min_level` (-20) and `max_level` are signed or in range, `step_level` clamps `min_level..=max_level` for PageUp/PageDown and `+`/`-`, the camera target and plane hit use `level as f32 * level_height` (right for negatives), the Level picker already lists `min_level..=max_level`, `paint_ground` writes any level and the Abyss (`abyss` checkbox, "Paint the Abyss (reserved)" in red, refused under a building, prop, actor or flooring), the status bar says "the Abyss" or "level N", and one test covers it. What is missing is presentation and the water rule. Recommended behaviour: **never refuse** a negative level and **never add water on its own**; the ocean floor is simply ground at a negative level, painted with the usual terrain and borders, and the editor only *tells* the author when a cell sunk below 0 has no water above it (a one-line status, not a block). The picker keeps ascending order `-20 … 9` (long row wraps), negative levels are tinted blue, the Abyss stays a separate red brush option and gains a tinted tile colour in the grid and the readout. Where the sea surface is drawn is the water card's job, not the editor's.

## Findings

1. **The signed-level work is in the tree.** `level: content::Level` (`mapedit.rs:211`), `min_level` (`:198`, read from the world at `:792`), `step_level` (`:1585`), camera targets `self.level as f32 * self.level_height` (`:1054,1069`), plane hit (`:2942`), picker `for l in self.min_level..=self.max_level` (`:2299`), set_level checkbox (`:2440`), right-click pick sets level or the Abyss (`:3002`), status bar (`:1925`), test `the_ground_brush_paints_below_0_and_the_abyss` (`:3381`). The note `negative-elevation.md` "As built" says the Abyss is a Ground brush option, not a value of `level`; the working level never becomes the Abyss. <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

2. **There is no water surface in the data.** A cell has one `level` and one `terrain`; water is a terrain (`Terrain.water`/`walk == "water"`, `water_kind()` "inland" or "oceanic", `crates/content/src/model.rs:1017-1432`), and the mesh keeps water flat (`mesh.rs:1345`). The shore field marks water cells and compares levels for equality (`crates/render/src/shore.rs:1-6`). So "under water" can only mean "a cell whose neighbours or whose own terrain is water". Nothing in the model stores "a sea above this floor", so the editor cannot refuse on a data rule, and adding water would mean overwriting terrains the author did not ask to change. <!-- checked: f435b16 | crates/content/src/model.rs, crates/world/src/mesh.rs, crates/render/src/shore.rs -->

3. **How the floor terrain follows the usual painting.** `paint_ground` already sets terrain (`terrain_index`) and level in one dab, with `set_level` choosing whether the level changes (`:1517-1558`); borders are redrawn through `need_ground`/`need_cells`. A floor therefore needs no new tool: choose a terrain (sand, rock, mud), tick "Set the level", pick -5, paint. Painting with "Set the level" off only retextures. <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

4. **Level readout is bare.** The Level row prints `l.to_string()` for every level (`:2299-2303`): 30 buttons in one wrapped row, no sign colour, no Abyss entry, and the tooltip talks only about "cells up" (`:2293`). The "Set the level to N" label (`:2440`) and the overlay outline for a rising/sinking cell (`:3251`) use no colour distinction. <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

5. **Overlays at negative heights.** Cursor and outline rects sit at `l * lh + 0.04` (`:3248,3252`), correct for negatives. The grid tint for painted cells (`:3305`) shows the Abyss at `level = -128` as `-128 * lh`, i.e. far below the map: the Abyss cell would be drawn with its overlay 128 levels down. (Inference from reading; not run.) <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

## Behaviour (decisions)

- **Selector.** Keep ascending order left to right, `-20 … 0 … max` (a negative reads as "down"; matches `PageUp` = up). Labels are the plain signed number (`-5`), level 0 is labelled `0` and underlined/bold as sea level. Negative levels use a blue-ish text colour (about `rgb(110,160,220)`), 0 and above keep the default; the selected one keeps `selectable_label`'s highlight. The tooltip adds "below 0: ocean floor when water lies above it (reserved depth -20)". The Abyss is **not** in this row: it stays the red "Paint the Abyss (reserved)" checkbox in the brush box (it cannot be a working level because the level drives camera and every tool's height), but the row shows a red `Abyss` chip, disabled and not clickable, at the end only while `abyss` is on, so the author sees which brush is active. The brush box's `Set the level to N` label shows `-5` for negatives and `the Abyss` while `abyss` is on (the checkbox is already disabled then).
- **Keys.** Unchanged: PageUp/PageDown and `+`/`-` step one level, clamped to `min_level..=max_level` (done). No key reaches the Abyss. Optional: `Home` jumps to 0 (sea level); not required.
- **Painting a negative level when there is no water above.** Allowed, never refused, never auto-water. Painting is data, and a dry pit or a pond-to-be is a legitimate map. Instead, after a stroke that sank a cell below 0, if no cell of the map has a water terrain (`walk == "water"` or `water_kind().is_some()`) within the brush's 8 neighbours at level >= the sunk cell's level, set `status` to "Level -5 under no water: nothing shows the sea over it yet; paint water at level 0 around it" (one line, once per stroke, not per cell). A cell painted with a water terrain at a negative level is left alone (a sunken lake is allowed).
- **Floor terrain.** Exactly the usual Ground painting (finding 3): no special terrain, no automatic sand. The shore/beach rule still applies between water and the floor's neighbours.
- **Abyss display.** In the grid overlay, a cell whose level is the Abyss was first planned to be drawn with a dark red tint at the map's lowest floor height; that overlay tint has since been removed, and painted Abyss cells show only as the shader's dark water (the red stays on the Abyss labels). Status bar keeps "the Abyss". The Abyss tooltip stays as written (`ABYSS_ABOUT`).
- **Undo/redo.** Level and terrain are saved with the map snapshots; negative cells and the Abyss need no special case. A ramp or jump end under a sinking cell keeps the existing "ramp is gone" / "jump's ends keep their level" rules.

## Changes in `crates/game/src/mapedit.rs`

Already done (do not redo): `level`/`min_level` types, `step_level`, camera target, PageUp/PageDown, `paint_ground` negative and Abyss, right-click pick, picker range, status bar text, one test. `paint_area` (areas, not levels) needs no change. There is no function named `set_level`: it is the `set_level: bool` field of the brush.

To do:

1. `toolbar` (`:2290-2304`): colour negative buttons blue, bold the 0 button, update the tooltip text, show the red inactive `Abyss` chip while `self.abyss`.
2. `brush_box` (`:2440`): the checkbox label shows `the Abyss` / signed level (`format!` already prints negatives; only the Abyss case is new).
3. `paint_ground` (`:1517`): collect whether any cell was sunk below 0 in the stroke and emit the one-line no-water hint at the end (a small helper `no_water_above(x, z, level) -> bool`).
4. Overlays (`:3305` and any `self.map.level[i] as f32 * lh` where the value can be `ABYSS`): clamp the height for Abyss cells.
5. Tests: the dab at -1, -20 (clamped) and the Abyss exists; add the hint case, the 0..-20 colour is a UI detail and needs no test. The `tools/*check.mjs` scripts drive the editor through hooks such as `uiAbyss` (`mark("uiAbyss", ...)`), so a script check can click it.

## Acceptance criteria

1. PageDown from 0 reaches -20 in 20 presses and stops; PageUp from -20 reaches 9 (the world's max); the readout and the picker show signed numbers; no key selects the Abyss.
2. Level 0 and negative levels are visibly distinct in the picker (colour), and the Abyss is red everywhere it appears (checkbox, chip, status bar, grid tint).
3. With "Set the level" on, terrain "sand" and level -5, a 3x3 dab sets nine cells to level -5 with terrain sand; undo restores both level and terrain; save and reload keeps `-5` (chunk) or its row character (row form); a 0-9 map saves identically to before.
4. The same dab beside water at level 0 prints no hint; with no water terrain around, it prints the one-line hint and still paints. Nothing is refused.
5. Painting the Abyss over a building, prop, actor or flooring is refused with a reason (already so); over a jump end it is skipped with a reason; a ramp on the cell is removed with a message.
6. The Abyss cell's overlay is drawn at the map's lowest floor, never 128 levels down; the pointer still finds the cell.
7. `cargo test -p engine-game` (or the workspace) and the node checks pass.

## Uncertainties

- **Where the sea is drawn.** Nothing I read draws a water surface over a lower floor; the water card of the goal must define it (a water terrain cell at level 0 next to a floor at -5, or a water level in the world settings). If that card changes the rule from "water is a terrain on a cell" to "sea level is a plane", the no-water hint (finding 2) must use its test. Confirm with its owner.
- **Auto-water vs hint** is a product call; I chose the hint (reversible, no surprise edits). If the user prefers "add water", the engineer would also need to choose the surface terrain and level.
- No build or tests were run (no shell); everything above is from reading the code, including the claim in finding 5 about the Abyss overlay height, which should be checked in the app.

## Recommendations

1. Picker tinting, 0 emphasis, tooltip and the Abyss chip (item 1 and 2 above), as the "Abyss as a paintable choice" item.
2. Abyss overlay height clamp (item 4), same item.
3. The no-water status hint and its test, in the ground-painting item.
4. Tell the engineers that the first engineer item (signed level state) is already satisfied by F-175, so it should reduce to confirming the clamps with a test and fixing any remaining `u8` use; ask the director to adjust that checklist.
5. Ask the water-card owner to say how a sea surface is represented before the hint rule is coded.
