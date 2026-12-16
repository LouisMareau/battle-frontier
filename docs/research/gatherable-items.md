# Gatherable items found in the world

Date: 2026-12-16. Author: Marlowe Finch. The findings are as they were when the card started; **What was built** and the final **Acceptance criteria**, each with the test that covers it, were added by Rotrigor once the slices landed.

## Question

The drops card landed `Item::source` ("drop", "gather" or none) and containers that hold one item. What is missing before the player can find gatherable items in the world, and what do the slices of the card have to deliver? We need the gaps, the rules for containers, the source of every existing item, and what the pickup looks and sounds like today.

## Answer in one paragraph

No second mechanism is needed. Containers already hold one item and remember it was taken (`took:MAP:X:Z`). Three things are missing. First, nothing refuses a droppable item in a container: the map check only tests that the item exists, and the editor's "Holds" picker lists every item. Second, no committed content uses containers at all: `content/data/props/` has no prop of category `container` and no map has an `item`, so the feature cannot be seen; only `potion` is tagged "gather" and the three IDPs are untagged. Third, the pickup is only a text line ("Found Potion!", or "…but there's no room left in Consumables."); there is no pickup sound and no distinct item-ball prop. Decisions taken here (none needs the user): a container may hold an item with no source, a gatherable item may sit in any number of containers, and no existing item is both droppable and gatherable.

## Findings

1. **The item model is done.** `Item::source` is a string, `droppable()` is `source == "drop"`, `gatherable()` is `source == "gather"`, `ITEM_SOURCES = ["drop", "gather"]` (`crates/content/src/model.rs` ~540-609). The item check rejects any other source word, so "both" cannot be written; the existing test `drops_and_where_items_come_from_are_checked` covers that, and `the_games_items_and_drops_hold` loads the committed items. <!-- checked: 772c451 | crates/content/src/model.rs, crates/content/src/lib.rs -->
2. **Gap (a), check.** The map check for a placed prop (`crates/content/src/lib.rs` ~1499-1506) reports "no such item", "holds an item but isn't a container" and "the container … holds nothing". It does not look at the item's source, so a droppable item in a container passes. The creature check is the model to copy: it names the item and says why (~726). <!-- checked: 772c451 | crates/content/src/lib.rs -->
3. **Gap (a), editor.** The "Holds" picker (`crates/game/src/mapedit.rs` ~2907-2917) fills its list from `self.content.items.iter()` with no filter, so it offers droppable items. The drops window in `mapedit/assets.rs` (~1766) already keeps a held droppable item visible with a warning; the picker should do the same for a stale one. <!-- checked: 772c451 | crates/game/src/mapedit.rs -->
4. **Pickup today.** `open_container` (`crates/game/src/mapedit/events.rs` ~328) finds the container in front of the player, says "Nothing more in it." if the flag `took:MAP:X:Z` exists, otherwise gives the item with `receive_item`: "Found Potion!"; for a bigger bag "Found X! The Bag is bigger: …"; with no room "Found X, but there's no room left in <pocket>." and the container keeps its item and its flag stays unset (test at ~1046-1073). The flag is saved with the story, so a taken container stays taken after a load. A container whose prop record names `emptied` is redrawn as that prop (`look_of`, `need_props`). A hook "received" reports the outcome for browser checks. <!-- checked: 772c451 | crates/game/src/mapedit/events.rs, crates/content/src/model.rs -->
5. **What is missing for an item-ball feel.** There is no committed container prop, so there is nothing to see; no pickup sound (`open_container` never calls `sound`, though `events.rs` ~195 has one for scripts and `audio.rs` has `play_once`); the flag key uses the container's floored centre, so two containers on the same cell would clash (the editor's footprint rule makes that unlikely, but the map check does not say it). <!-- checked: 772c451 | crates/game/src/mapedit/events.rs, crates/game/src/audio.rs -->
6. **Existing items (c).** Source in `content/data/items/` today, and what it should be:

| Item | Today | Should be | Why |
|---|---|---|---|
| `potion` | gather | gather | Consumable. |
| `idp` | none | gather | Capture tool, found in the world like Poké Balls. |
| `idp_reinforced` | none | gather | Same. |
| `idp_prime` | none | none | Rare tier: shops or story gifts later; keep it out of random containers for now. |
| `droplet_bead`, `flint_shard`, `fur_tuft`, `moss_clump`, `moth_dust`, `pebble_chip`, `sap_drop`, `sprig`, `stone_shard` | drop | drop | Creature materials. |

No item is both. Nothing in `temporary/` is touched.
7. **Containers and no-source items (b).** A story item or key item with no source (a map, the bigger bag) is given by containers in the existing test (`Found Map!`). Refusing it would break a legitimate use, so a container may hold a gatherable item or an item with no source; only a droppable one is refused. A gatherable item may sit in many containers: each container has its own `took` flag, there is no uniqueness rule and no need for one.

## Uncertainties

- Which props are containers is not known: `content/data/props/` has none. The content slice must add one (a chest or crate with an `emptied` look) or reuse a model; ask the engineer to check `docs/maps.md` for the category before writing it. **Resolved:** the pickup slice added `item_ball` (category `container`, blocks, `emptied` `item_ball_taken`, a prop with no parts that doesn't block), and the content slice placed three on Route 1.
- Whether `idp_prime` should be gatherable is a design taste, not a rule; it is easy to change later. **Resolved:** left with no source.
- Sound: the audio files in `content/assets/sounds/` were not listed; the pickup slice must pick or generate one (`tools/make_sounds.py`). **Resolved:** `pickup()` in `tools/make_sounds.py` makes `content/assets/sounds/pickup.wav` (two bright notes a fifth apart, 0.45 s), played at volume 0.7 when the item reaches the Bag.

## Recommendations

Each slice is separable; the acceptance criteria below say where each is tested.

1. Refusal slice (check and editor), no content needed: tests use fake items.
2. Content slice: tag the IDPs, add a container prop, put a few containers on Route 1.
3. Pickup slice: sound and a visible prop; independent of the refusal.
4. Docs slice after the others.

## What was built

The three slices landed as the recommendations said, with one change: the container prop came with the pickup slice, not the content slice. What each left in the code, checked in the source:

- **Refusal.** `check_map` (`crates/content/src/lib.rs`) says `holds "X", which is droppable: containers hold gatherable items` for a container holding a droppable item; a gathered item, an item with no source and one item in several containers pass, and the three messages that were there before (no such item, holds nothing, not a container) are unchanged. The Holds picker (`crates/game/src/mapedit.rs`) lists only the items that aren't droppable (hook `holdable`), shows a droppable one already held by name with a warning (hook `holdsdropped`) and never changes it on its own.
- **Pickup.** `open_container` (`crates/game/src/mapedit/events.rs`) pushes `sounds/pickup.wav` at volume 0.7 (`PICKUP_SOUND`, `PICKUP_VOLUME`) onto the story's one-shots when the item reaches the Bag, never on a second open or with no room; the file is looked up in the map's space's assets. Taking an item resets the walker's blocked cells; `MapEditor::foot_blocked` (over `WorldMap::blocked_but` in `crates/world/src/lib.rs`) leaves out a taken container whose emptied look doesn't block, and `walk.rs`, `actors.rs` and `zones.rs` use it. The maps around the open one (`around.rs`) still use plain `blocked`, without the flags. The flag `took:MAP:X:Z` and the emptied look (`stream::emptied_look`) are as before.
- **Item ball.** `content/data/props/item_ball.json`: category `container`, 1 × 1, height 0.44, blocks, unstackable, a stand-in of two spheres (cream and red), a dark band and a cream button, `emptied` `item_ball_taken`. `item_ball_taken.json`: category `container`, height 0, no parts, doesn't block.
- **Content.** `idp` and `idp_reinforced` got `"source": "gather"`, `idp_prime` kept none, the nine materials stay `drop`. Route 1 (`content/data/maps/route_1.json`) has three `item_ball`, all at level 0: `potion` at [47.5, 249.5], `idp` at [7.5, 231.5] and `idp_reinforced` at [26.5, 195.5].
- **Not done.** No world-crate test and no browser check (`tools/*check.mjs`) drives a container, and nobody has looked at the ball in the running game. The content check still exits 1 on 9 problems older than this card (props missing from `content/` on `route_1` and `test_meadow`, three Route 1 ramp feet), none about containers or items.

<!-- checked: 772c451+work | crates/content/src/lib.rs, crates/content/src/model.rs, crates/game/src/mapedit.rs, crates/game/src/mapedit/events.rs, crates/game/src/mapedit/stream.rs, crates/game/src/mapedit/around.rs, crates/world/src/lib.rs, content/data/props/item_ball.json, content/data/props/item_ball_taken.json, content/data/items/idp.json, content/data/items/idp_reinforced.json, content/data/items/idp_prime.json, content/data/maps/route_1.json, crates/content/tests/item_ball.rs, tools/make_sounds.py -->

## Acceptance criteria

Final, with the test that covers each. The first version's wording is kept where it still holds; where the slices went another way, the change is said.

1. The map check reports a container holding a droppable item, with the prop, the cell, the item and the reason: `maps/meadow: "chest" at [0.5, 0.5] holds "fur_tuft", which is droppable: containers hold gatherable items`. **Tested:** `containers_hold_gatherable_items_never_droppable_ones` in `crates/content/src/lib.rs`, with fake items and props; it also pins the three messages that were there before (no such item, holds nothing, not a container).
2. The same check accepts a container holding a gatherable item, one holding an item with no source, and one gatherable item in two containers. **Tested:** the same test (its first map gets no word).
3. The editor's "Holds" picker lists no droppable item; a droppable item already held stays visible, marked with a warning, and isn't changed. **Tested:** `the_holds_picker_lists_no_droppable_item` in `crates/game/src/mapedit.rs` (`mapedit::tests`), through the hooks `holdable` (`potion,map`, never `fur_tuft`) and `holdsdropped`.
4. No committed item is both droppable and gatherable, `idp` and `idp_reinforced` are gatherable and `idp_prime` has no source. **Tested:** in `crates/content/src/lib.rs`, `drops_and_where_items_come_from_are_checked` (a source that is neither word is refused; a list of two is refused when the file is read), `the_games_items_and_drops_hold` (Potion gathered, every drop named, described and priced) and `the_games_gathered_items_lie_on_route_1` (the three IDPs' sources).
5. A committed container prop with an `emptied` look exists, and Route 1 has at least two containers holding gatherable items that the check says nothing about. **Tested:** `the_item_ball_is_a_container_gone_once_taken` in `crates/content/tests/item_ball.rs` (the two props' shape, the check silent on them, both written back byte for byte) and `the_games_gathered_items_lie_on_route_1` (at least two `item_ball` on Route 1, each holding a gathered item, the check silent on them). *Changed from the first version:* no test was added in `crates/world/tests`, and `tools/mapcheck.mjs` and `tools/worldcheck.mjs` were not extended (they open `test_meadow` and `east_field`, never Route 1). The check as a whole is not clean: it reports 9 problems older than this card (see **What was built**), none about containers or items.
6. Opening a container puts its item in the Bag, sets `took:MAP:X:Z`, and a second open says "Nothing more in it."; with a full pocket the item stays and the flag stays unset. **Tested:** `a_container_in_front_gives_its_item_once_and_keeps_it_while_the_bag_is_full` in `crates/game/src/mapedit/events.rs`, unchanged and passing.
7. A taken container stays taken after a save and a load. **Tested:** `an_item_ball_taken_is_gone_and_stays_gone_after_a_save_and_a_load` in `events.rs`: the `SaveGame` goes through JSON and its flags and Bag are loaded into a fresh editor, as `new_play` does; the ball is still its emptied look, walked through, and says "Nothing more in it." with no sound.
8. Taking an item plays a pickup sound, and a container holding an item is a visible prop (the item ball). **Tested:** `taking_a_containers_item_plays_the_pickup_sound` in `events.rs` (once; not on a second open or when there's no room) and the test of criterion 7 (the ball blocks until taken, then is drawn as `item_ball_taken` with no parts and walked through); `the_item_ball_is_a_container_gone_once_taken` checks that `item_ball` has parts to see and that `content/assets/sounds/pickup.wav` exists.
9. Nothing under `temporary/` changes; `cargo test` for content, world, core and game and clippy as CI runs it pass. **Checked by the reviewer.** The engineers and cleaners report `cargo test --workspace` green and `cargo clippy --workspace --all-targets -- -D warnings` clean after each slice.
10. `docs/maps.md`, `docs/editor.md`, `docs/content.md` and `content/README.md` describe the source field, containers, the refusal, the Holds picker and the flag, and this note lists where each criterion is tested. **Written:** `docs/content.md` (**Items and drops**), `content/README.md` (**Items**, and the placed prop's `item`), `docs/maps.md` (**Containers and gatherable items**, and the **Props** bullet), `docs/editor.md` (**Holds**, under **Place and Select**), and `docs/game.md` (the Bag's containers, which the pickup changed). **Checked by the reviewer.**

## Changes

2026-12-16: first version.
2026-12-16: the slices landed. **What was built** added, the uncertainties resolved in place, and each acceptance criterion given the test that covers it; criterion 5 says what was not done (Rotrigor).
