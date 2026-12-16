//! What beaten creatures leave, as in Dofus: each creature's drops (`content::ItemDrop`)
//! rolled one by one, each on its own chance, so one can leave nothing, one thing or several.
//! The team's prospecting raises every chance in proportion (100 leaves them as written),
//! never past certain, and a drop locked behind more prospecting than the team has can't
//! come at all. Seeded, so the same battle always leaves the same.

use content::ItemDrop;

use crate::battle::{Battle, Outcome, Side};
use crate::dex::Rng;

/// What dropped: an item and how many of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub item: String,
    pub count: u32,
}

/// A drop's chance, 0 to 1, at the team's `prospecting` (a percent, 100 as written): its
/// rate raised in proportion, at most certain; none under its lock.
pub fn chance(drop: &ItemDrop, prospecting: u16) -> f64 {
    if prospecting < drop.min_prospecting {
        return 0.0;
    }
    (drop.rate * prospecting as f64 / 10_000.0).clamp(0.0, 1.0)
}

/// Every table rolled, in order, each drop once, from `seed`: two draws each (its chance, how
/// many), whether it comes or not, so one drop's luck or lock never shifts another's. The
/// same item from several drops is one line, where it first came.
pub fn roll(tables: &[&[ItemDrop]], prospecting: u16, seed: u32) -> Vec<Dropped> {
    let mut rng = Rng::new(seed);
    let mut out: Vec<Dropped> = vec![];
    for drop in tables.iter().flat_map(|t| t.iter()) {
        let comes = rng.chance(chance(drop, prospecting));
        let [lo, hi] = drop.count;
        let n = rng.int(lo as i32, hi.max(lo) as i32).max(0) as u32;
        if !comes {
            continue;
        }
        match out.iter_mut().find(|d| d.item == drop.item) {
            Some(d) => d.count += n,
            None => out.push(Dropped { item: drop.item.clone(), count: n }),
        }
    }
    out.retain(|d| d.count > 0);
    out
}

/// The foe's creatures beaten in a battle won (their species, in party order): every one
/// knocked out. One caught isn't (it never fainted), nor is anything in a battle lost or
/// run from.
pub fn defeated(b: &Battle) -> Vec<usize> {
    if b.outcome != Some(Outcome::Win) {
        return vec![];
    }
    b.side(Side::Foe).party.iter().filter(|m| m.hp <= 0).map(|m| m.species).collect()
}

/// What a battle won leaves, at the team's `prospecting`: the tables of the creatures it beat,
/// rolled from the battle's seed (mixed, so the drops aren't the battle's own first draws).
pub fn after_battle(b: &Battle, prospecting: u16) -> Vec<Dropped> {
    let tables: Vec<&[ItemDrop]> = defeated(b).into_iter().map(|s| b.dex.species[s].drops.as_slice()).collect();
    roll(&tables, prospecting, b.seed ^ 0x5bd1_e995)
}
