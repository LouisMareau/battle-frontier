# Content

The two spaces a record can live in, the collections, and how the browser loads them. Moved from the README, text unchanged. See also `content/README.md` and `temporary/README.md`.

## Content

Two spaces with the same layout, `data/<collection>/<id>.json` (one record per file) and
`assets/` (the pictures and sounds the records name):

| Space | What | In git |
|---|---|---|
| `content/` | The game's own content. What the public game ships. | Yes |
| `temporary/` | Local placeholders, imported by a private tool that isn't part of the repository: creatures, moves, abilities, items, types, pictures and battle maps to develop with until the game has its own. | Never (`.gitignore`) |
| `private/` | The author's local tools and prototypes, and the map editor's model requests (`private/requests/`: pictures, often other artists' work). | Never (`.gitignore`) |

The collections: `types`, `creatures`, `moves`, `abilities`, `items`, `natures`,
`growth_rates`, `egg_groups`, `regions`, `encounters`, `parties`, and for the world
`settings`, `terrains`, `props`, `maps`, `spawns`, `worlds`, `templates`, `fx`, `modules`, `vfx`, `emitters`; their fields are in `crates/content/src/model.rs` (`vfx` and `emitters`, the particle systems and their shared emitters, in `crates/content/src/vfx.rs`; see [vfx.md](vfx.md)).
`content format` rewrites `content/`'s records in the layout the editor saves (short lists
on one line, one map row or placed prop per line), so every change reads as a small diff. Ids are lowercase slugs and records refer to each other by
id. A record in `content/` replaces the temporary one with the same id, which is how
placeholders get replaced one by one; the content browser (the editor's Menu: "Content")
shows every record with its space and flags each one that's still temporary.

Mechanics are named by `effect` keys the engine knows, never by ids or names: abilities
and moves carry an `effect`, types list the statuses they're immune to, and the few rules
about particular types (weather and water/fire, ground against electric paralysis...) find those
types by id and simply don't apply if the content has none. A brand new ability can use an
existing mechanic under its own name.

The game's own creatures, their types and type chart, moves and abilities, the numbers and stat totals kept for their evolutions, and how to add a creature are in [roster.md](roster.md).

## Items and drops

An item is a record in `data/items/`. Besides its name, number and description it has a **Category**, a **Cost** and optional effects. The category is the field `pocket` (the Bag pocket the item goes in, one of the pockets in `settings/world.json`'s `bag`: `consumables`, `items` and `idps` in the game's own content) and the cost is the field `price`; both keep the names they had. The effects stay where they were: `battle_use` (what a battle does with it), `field_use` and `hold_effect`. `size` and `stack` say how many cells it takes in the Bag and how many fit in one.

The field `source` says where an item comes from: `drop` (a creature leaves it after a won battle), `gather` (it is found in the world, in a container on a map), or absent (neither: a bought, given or story item). It is one field, so an item is never both dropped and gathered, and the check refuses any other word in it. A `gather` item never drops, and a `drop` item is never put in a container; an item with no source may be given by a container too (a story item, a bigger bag). Today Potion, IDP and Reinforced IDP are gathered, Prime IDP has no source, and the nine materials are drops. Where the containers are and how an item is picked up is in [maps.md](maps.md) (**Containers and gatherable items**) and [game.md](game.md); the editor's **Holds** picker is in [editor.md](editor.md).

The game's own items are the three IDPs (`idp`, `idp_prime`, `idp_reinforced`, which catching, the default Bag and the dispenser need), Potion, and nine drop materials: `fur_tuft`, `pebble_chip`, `stone_shard`, `flint_shard`, `sprig`, `sap_drop`, `moss_clump`, `droplet_bead` and `moth_dust`. Super Potion, Hyper Potion, Ether, Full Heal, Revive and Scooter were removed from `content/`.

A creature's `drops` is its drop table, a list of entries. Each entry has:

- `item`: the id of an item whose `source` is `drop`.
- `rate`: the chance in percent, decimals allowed (`12.5`), above 0 and at most 100.
- `count`: `[min, max]`, how many come when it drops; it defaults to `[1, 1]`.
- `min_prospecting`: optional; the entry only rolls when the team's prospecting is at least this.

The roll is the Dofus way. Each entry is rolled on its own, so one creature can drop none, one or all of its items, and one entry never changes another's result. The chance of an entry is `rate × prospecting / 100`, capped at 100%. Prospecting is the team's value: today it is `base_prospecting` in `settings/world.json`, which is 100 unless it says otherwise, so the chance is the plain `rate`. Equipment and creature passives will raise it later; neither exists yet. The same item dropped by several creatures is one line with the counts added.

The content check (`cargo run -p engine-content --bin content -- check`) rejects a drop that names a missing item, a gathered item or one whose `source` is not `drop`, a placeholder item named by one of the game's own creatures, a rate that is not above 0 and at most 100, a bad `count` (a min under 1, or above the max), and the same item twice in one table. It also rejects a `source` that is not `drop` or `gather`, a droppable item in a pocket the Bag does not have, and a `base_prospecting` of 0. On a map, it rejects a container holding a droppable item (`maps/route_1: "item_ball" at [7.5, 231.5] holds "fur_tuft", which is droppable: containers hold gatherable items`), a container holding nothing, an item on a prop that isn't a container, and an item that doesn't exist; the messages are in [maps.md](maps.md), **Containers and gatherable items**.

To add a droppable item:

1. Write `content/data/items/<id>.json` with its name, number, description, `pocket`, `price`, `size`, `stack` and `"source": "drop"`.
2. Add `{ "item": "<id>", "rate": 20 }` to the `drops` of each creature that leaves it (the editor's asset browser edits both: [editor.md](editor.md)).
3. Run the content check and `cargo test -p engine-content -p engine-core`.

To add a gatherable item:

1. Write `content/data/items/<id>.json` the same way, with `"source": "gather"` (or pick *gathered* on its row in the asset browser's Items list).
2. Put an item ball (the prop `item_ball`) down on a map with the Place tool, select it and pick the item under **Holds** ([editor.md](editor.md)); the picker offers no droppable item. The placed prop gets `"item": "<id>"` in the map's record.
3. Run the content check and `cargo test -p engine-content`.

The seven starters have tables: [roster.md](roster.md). What the player sees after a win, and when picking an item up, is in [game.md](game.md).

<!-- checked: 772c451+work | crates/content/src/model.rs, crates/content/src/lib.rs, content/data/items/potion.json, content/data/items/idp.json, content/data/items/idp_reinforced.json, content/data/items/idp_prime.json -->

The browser loads each space as one `bundle.json` (`content bundle content`, which Trunk
runs before every web build; the import writes temporary/'s). A deployed site only has
`content/`; locally, `tools/serve.mjs` adds `temporary/` next to it.
