//! Battles from the content: its encounters (wild, trainer, gym), regions and the player's
//! party. What's fixed in code here is only the battle bag, until items come from content.

use content::{Encounter, Member};
use rules::battle::{BattleKind, Item};
use rules::config::Period;
use rules::mon::MonSpec;

pub const DEFAULT_BAG: [(Item, u32); 9] = [
    (Item::Potion, 5), (Item::SuperPotion, 3), (Item::HyperPotion, 1), (Item::Ether, 3), (Item::FullHeal, 2),
    (Item::Revive, 2), (Item::Idp, 10), (Item::ReinforcedIdp, 5), (Item::PrimeIdp, 3),
];

pub fn kind_of(e: &Encounter) -> BattleKind {
    match e.kind.as_str() {
        "wild" => BattleKind::Wild,
        "trainer" => BattleKind::Trainer,
        _ => BattleKind::Gym,
    }
}

pub fn kind_label(e: &Encounter) -> String {
    match kind_of(e) {
        BattleKind::Wild => "WILD".into(),
        BattleKind::Gym => "GYM RULES".into(),
        BattleKind::Trainer => format!("TRAINER {}V{}", e.size, e.size),
    }
}

pub fn period_key(p: Period) -> &'static str {
    match p {
        Period::Morning => "morning",
        Period::Day => "day",
        Period::Night => "night",
    }
}

/// Who's around a wild encounter at this time of day (the first list if none for it).
pub fn pool(e: &Encounter, p: Period) -> Vec<(String, u8)> {
    e.pools.get(period_key(p)).or_else(|| e.pools.values().next()).cloned().unwrap_or_default()
}

/// The wild encounter a roaming `creature` is battled in, for a player there (`underwater`,
/// at `level`): the first wild one whose condition matches and that has it in a pool. None:
/// it's only scenery.
pub fn wild_encounter<'a>(encounters: impl IntoIterator<Item = &'a Encounter>, creature: &str, underwater: bool, level: content::Level) -> Option<&'a Encounter> {
    encounters.into_iter().find(|e| kind_of(e) == BattleKind::Wild && e.condition.matches(underwater, level) && e.pools.values().flatten().any(|(c, _)| c == creature))
}

/// A team member as the rules make creatures; `move_level` when it names no move levels.
pub fn spec(m: &Member, move_level: u8) -> MonSpec {
    MonSpec {
        species: m.creature.clone(),
        name: Some(m.name.trim().to_string()).filter(|n| !n.is_empty()),
        level: m.level,
        moves: m.moves.clone(),
        move_levels: if m.move_levels.is_empty() { vec![move_level; 4] } else { m.move_levels.clone() },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::Condition;

    /// A roaming creature's battle: a wild encounter listing it, where the player is.
    #[test]
    fn a_roamer_is_battled_in_the_wild_encounter_that_lists_it_where_the_player_is() {
        let e = |id: &str, kind: &str, who: &str, condition: Condition| Encounter {
            id: id.into(),
            kind: kind.into(),
            pools: [("day".to_string(), vec![(who.to_string(), 5)])].into_iter().collect(),
            condition,
            ..Default::default()
        };
        let list = [
            e("gym", "gym", "finling", Condition::default()),
            e("shallows", "wild", "finling", Condition { underwater: Some(true), elevation: Some([-3, -1]) }),
            e("deeps", "wild", "finling", Condition { underwater: Some(true), elevation: Some([-20, -4]) }),
            e("meadow", "wild", "hopper", Condition { underwater: Some(false), elevation: None }),
        ];
        let pick = |who: &str, underwater: bool, level: content::Level| wild_encounter(&list, who, underwater, level).map(|e| e.id.as_str());
        assert_eq!(pick("finling", true, -2), Some("shallows"));
        assert_eq!(pick("finling", true, -6), Some("deeps"));
        assert_eq!(pick("finling", false, 0), None, "no wild encounter for it out of the water (the gym isn't wild)");
        assert_eq!(pick("hopper", false, 2), Some("meadow"));
        assert_eq!(pick("hopper", true, -2), None, "the meadow's isn't underwater");
        assert_eq!(pick("nobody", true, -2), None, "listed nowhere: scenery");
    }
}
