# The roster

The game's own creatures: the five types and how they hit each other, the seven starters with their stats, abilities and moves, where they will live on Route 1, the numbers and stat totals kept free for their evolutions, and how to add a creature. Everything here is data in `content/data/`; the fields are in `crates/content/src/model.rs`.

## Types

Five types, in this order (`content/data/types/<id>.json`):

| Order | Id | Name | Short | Colour |
|---|---|---|---|---|
| 1 | `normal` | Normal | NOR | `#b5aa96` |
| 2 | `rock` | Rock | ROC | `#8c7b6b` |
| 3 | `grass` | Grass | GRA | `#5fae4a` |
| 4 | `water` | Water | WAT | `#3f8fd8` |
| 5 | `bug` | Insect | INS | `#c2b83a` |

The Insect type's id is `bug`: the engine finds the few types its rules name by id (the pinch abilities look for `grass`, `water` and `bug`), so the id stays `bug` while players see "Insect".

How hard an attack of the row's type hits a creature of the column's type (a type's record lists only what isn't 1, in `against`):

| Attack \ Defender | Normal | Rock | Grass | Water | Insect |
|---|---|---|---|---|---|
| Normal | 1 | 0.5 | 1 | 1 | 1 |
| Rock | 1 | 0.5 | 1 | 1 | 2 |
| Grass | 1 | 2 | 0.5 | 2 | 0.5 |
| Water | 1 | 2 | 0.5 | 0.5 | 1 |
| Insect | 1 | 0.5 | 2 | 1 | 0.5 |

A ring: Water beats Rock, Rock beats Insect, Insect beats Grass, Grass beats Water and Rock. Normal is weak to nothing and strong against nothing. No type is immune to anything.

## The seven starters

All seven are single-type base forms, and each one's base stats add up to 300.

| # | Id | Name | Type | HP | Atk | Def | Spe | SpA | SpD | Ability | Growth | Egg groups | Catch rate |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | `tumbelin` | Tumbelin | Normal | 60 | 50 | 45 | 55 | 40 | 50 | Springy Feet | medium_fast | field | 255 |
| 20 | `cobbin` | Cobbin | Rock | 60 | 58 | 80 | 25 | 32 | 45 | Stout Heart | slow | mineral | 220 |
| 30 | `flintail` | Flintail | Rock | 48 | 72 | 52 | 58 | 28 | 42 | Sharp Scales | medium_fast | mineral, field | 150 |
| 40 | `sprigget` | Sprigget | Grass | 50 | 45 | 45 | 50 | 55 | 55 | Thick Leaf | medium_fast | plant | 190 |
| 50 | `mossle` | Mossle | Grass | 70 | 35 | 55 | 25 | 50 | 65 | Mossy Coat | slow | plant, field | 120 |
| 60 | `dribbet` | Dribbet | Water | 52 | 48 | 48 | 55 | 52 | 45 | Brimful | medium_fast | water, field | 235 |
| 70 | `wickmoth` | Wickmoth | Insect | 40 | 40 | 35 | 70 | 65 | 50 | Flutter Rush | fast | insect | 190 |

- **Tumbelin**: a round, fluffy furball that rolls away like a tumbleweed when startled. The all-rounder, and the easiest catch.
- **Cobbin**: a squat tortoise with a cobblestone shell that passes for a stone. The tank.
- **Flintail**: a lean lizard whose tail ends in a flint blade, quick for a Rock. The striker.
- **Sprigget**: a small sprout with a twig and two leaves on its head, always turned to the sun.
- **Mossle**: a slow moss-backed sloth with mushrooms on its shoulders. The bulky one.
- **Dribbet**: a smiling tadpole with a droplet on its head.
- **Wickmoth**: a small moth whose wings glow like a lantern wick. The fastest.

Moves learnt by level (`learnset.level`); a wild one at level 5 knows every move up to its level:

| Creature | Level 1 | Later |
|---|---|---|
| Tumbelin | Nudge, Brace | Skitter (5), Rally Cry (9) |
| Cobbin | Pebble Toss, Harden Shell, Nudge | Shale Slam (7) |
| Flintail | Pebble Toss, Skitter | Flint Edge (6), Rally Cry (10) |
| Sprigget | Leaf Flick, Nudge | Sap Drain (5), Drowsy Pollen (9) |
| Mossle | Nudge, Leaf Flick, Brace | Sap Drain (5) |
| Dribbet | Bubble Pop, Nudge | Splash Rush (5), Lily Guard (8) |
| Wickmoth | Dust Wing, Skitter | Sting Jab (5), Glow Dance (9) |

Natures, effort, egg groups and evolutions are in the records but don't change a battle yet: the stat formula (`crates/core/src/mon.rs`) uses the base stats, the level and the individual values only.

### Abilities

Each starter has one; its `effect` is a key the engine knows (`ABILITY_EFFECTS` in `crates/content/src/model.rs`). Deep Lungs (number 1, `dive`) is the game's older ability, kept for a passive Dribbet will learn later; no starter has it.

| # | Id | Name | Effect | What it does |
|---|---|---|---|---|
| 2 | `springy_feet` | Springy Feet | `sure_escape` | Always gets away safely from a wild battle. |
| 3 | `stout_heart` | Stout Heart | `no_flinch` | Cannot be made to flinch. |
| 4 | `sharp_scales` | Sharp Scales | `contact_damage` | Hurts the attacker a little when hit by a contact move. |
| 5 | `thick_leaf` | Thick Leaf | `pinch_grass` | Grass moves get stronger when its HP is low. |
| 6 | `mossy_coat` | Mossy Coat | `shed_status` | May shed a status condition each round. |
| 7 | `brimful` | Brimful | `pinch_water` | Water moves get stronger when its HP is low. |
| 8 | `flutter_rush` | Flutter Rush | `speed_up_each_round` | Its Speed rises a little every round. |

### Moves

Seventeen moves; their `effect` keys are the engine's own (`crates/core/src/moves.rs`, written in lower case in the records). Status moves have no power and, aimed at the user, no accuracy.

| # | Id | Name | Type | Kind | Power | Acc. | PP | Effect |
|---|---|---|---|---|---|---|---|---|
| 1 | `nudge` | Nudge | Normal | physical | 40 | 100 | 35 | `hit` |
| 2 | `skitter` | Skitter | Normal | physical | 40 | 100 | 30 | `priority_hit` (priority 1) |
| 3 | `brace` | Brace | Normal | status | | | 30 | `defense_up` |
| 4 | `rally_cry` | Rally Cry | Normal | status | | | 30 | `attack_up_2` |
| 5 | `pebble_toss` | Pebble Toss | Rock | physical | 50 | 90 | 15 | `hit` |
| 6 | `shale_slam` | Shale Slam | Rock | physical | 65 | 85 | 15 | `defense_down_hit` (20%) |
| 7 | `harden_shell` | Harden Shell | Rock | status | | | 30 | `defense_up_2` |
| 8 | `flint_edge` | Flint Edge | Rock | physical | 55 | 95 | 15 | `high_critical` |
| 9 | `leaf_flick` | Leaf Flick | Grass | physical | 45 | 100 | 25 | `hit` |
| 10 | `sap_drain` | Sap Drain | Grass | special | 40 | 100 | 10 | `drain_hit` |
| 11 | `drowsy_pollen` | Drowsy Pollen | Grass | status | | 75 | 15 | `drowsy` |
| 12 | `bubble_pop` | Bubble Pop | Water | special | 40 | 100 | 30 | `speed_down_hit` (10%) |
| 13 | `splash_rush` | Splash Rush | Water | physical | 50 | 100 | 20 | `hit` |
| 14 | `lily_guard` | Lily Guard | Water | status | | | 30 | `special_defense_up` |
| 15 | `dust_wing` | Dust Wing | Insect | special | 40 | 100 | 25 | `accuracy_down_hit` (30%) |
| 16 | `sting_jab` | Sting Jab | Insect | physical | 50 | 100 | 20 | `poison_hit` (20%) |
| 17 | `glow_dance` | Glow Dance | Insect | status | | | 20 | `special_attack_up` |

A move's MP cost comes from its PP (`crates/core/src/config.rs`): the fewer PP, the dearer.

### Drops

Each starter has a drop table of two materials (`drops` in its record; how the roll works and how to add an item is in [content.md](content.md)). The first is common, at 40% (Flintail's, 35%); the second is uncommon, at 10%. Every count is 1.

| Creature | Common (40%) | Uncommon (10%) |
|---|---|---|
| Tumbelin | Fur tuft (`fur_tuft`) | Pebble chip (`pebble_chip`) |
| Cobbin | Pebble chip | Stone shard (`stone_shard`) |
| Flintail | Flint shard (`flint_shard`), 35% | Stone shard |
| Sprigget | Sprig (`sprig`) | Sap drop (`sap_drop`) |
| Mossle | Moss clump (`moss_clump`) | Sap drop |
| Dribbet | Droplet bead (`droplet_bead`) | Sprig |
| Wickmoth | Moth dust (`moth_dust`) | Droplet bead |

### The other records they use

- **Growth rates** (`growth_rates/`, the total Exp for each level 0 to 100): `fast` (4n³/5, rounded down), `medium_fast` (n³), `slow` (5n³/4, rounded down), with n the level; levels 0 and 1 are 0.
- **Egg groups** (`egg_groups/`): `field`, `mineral`, `plant`, `water`, `insect`.
- **Natures** (`natures/`): 25. Five change nothing (`plain`, `even`, `steady`, `middling`, `ordinary`, numbers 1 to 5); each of the other 20 raises one stat and lowers another (numbers 6 to 25).
- **Region** (`regions/frontier.json`): Frontier, the starter lands. Its `map` is empty and stays so: battles will be staged on the overworld map in a later card, not on a battle map.
- **Encounter** (`encounters/route_1_wild.json`): the seven, once each, at level 4 (Flintail and Mossle at 5), morning, day and night. It lists them for Test battles. Today a battle still loads its region's battle map (`content/assets/maps/<map>/scene.json`) and Frontier has none, so picking it shows an error and goes back to the menu until battles are staged on the overworld map.

### Pictures

Each starter has stand-in pictures in `content/assets/creatures/<id>/`: `front.png` and `back.png` (64 by 64, transparent, the creature standing on the bottom row) and `icon.png` (32 by 32). They are simple shapes in the creature's colour, made to be replaced. The record's `sprites` names them and gives `front_box` and `back_box`, the pixels the creature fills, `[x0, y0, x1, y1)`: the battle stage stands the creature on its box's bottom and centres it on the box. A creature with no pictures is invisible in battle (only its shadow and HP plate show).

## Where they will live on Route 1

Planned, not placed yet: Route 1 has no spawns, so nothing roams it until its zones are painted with the map. The plan:

| Creature | Where | How often |
|---|---|---|
| Tumbelin | meadow (grass, tall grass), also the rocks and the shore | common |
| Cobbin | rocks (rock, stones) | common |
| Dribbet | shore (sand and the cells beside the water) | common |
| Flintail | rocks | uncommon |
| Sprigget | meadow and woods | uncommon |
| Wickmoth | meadow and woods, rarer at night | uncommon |
| Mossle | woods only, coming out of the trees | rare |

A zone's spawner picks evenly from its pool, so a creature is made commoner by listing it more than once (`docs/maps.md`, spawns). The intended pools are in the vault note **Starter creatures design**.

## Numbers and stat totals kept for evolutions

- **Numbers:** each family owns a block of ten. The base form takes the block's first number (Tumbelin 10, Cobbin 20 … Wickmoth 70), a second stage the next (+1), a third stage the one after (+2), and branches chosen by stats take +3 to +9. Numbers 1 to 9 and from 80 on are free for new families, so nothing is ever renumbered. Records refer to each other by id; the number is only the creature's place in the index.
- **Stat totals:** a base form totals 300, a second stage 405, a third stage 525. Branch forms of the same stage have the same total, its points moved to what the branch is good at.
- **Room to branch:** the evolution methods `level_attack_higher`, `level_attack_equal` and `level_attack_lower` compare Attack and Defense, so the starters with the two close (Tumbelin 50/45, Sprigget 45/45, Dribbet 48/48) can branch any way; Cobbin and Flintail lean one way by design, and Mossle and Wickmoth would branch by item or friendship. No starter has `evolutions` yet.

## Adding a creature

1. **Pick its number** from a free block of ten (above) and its stats from the totals (300 for a new base form).
2. **Check its name** is the game's own: `python tools/check-names.py content/data/creatures/<id>.json` must say "no forbidden names". Never take a name or a picture from `temporary/`.
3. **Write the record** `content/data/creatures/<id>.json` (fields in `Creature`, `crates/content/src/model.rs`): its types (one or two), `base_stats`, `abilities`, `growth_rate`, `egg_groups` and `learnset.level` as `[level, move]`, each naming a record that exists, and a `drops` table of items whose `source` is `drop`; a new move or ability needs a record of its own, with an `effect` the engine knows (above). The editor's Content browser writes records too.
4. **Give it pictures**: `front.png`, `back.png` and `icon.png` under `content/assets/creatures/<id>/`, named in `sprites` with their `front_box` and `back_box` (never left at zeros with a picture).
5. **Check it**: `cargo run -p engine-content --bin content -- check` (every reference), the layout the editor saves (`content format` rewrites every record of `content/`, so run it on a copy with `GAME_ROOT` set to the copy and take back only your record) and `cargo test -p engine-content -p engine-core`.
6. **Make it findable**: add it to an encounter's pools to try it in Test battles, and to a map's spawns to have it roam (`docs/maps.md`).
7. **Add it to this page.**
