//! What a battle won leaves (`rules::drops`), into the Bag: each item kept where its pocket
//! has room; for each one that finds none, the results screen asks: throw it away, or throw
//! away something in that pocket to make room for it (only what, gone, leaves room). Shown
//! on the results screen; in a battle with no Bag (the editor's Test battles) rolled and
//! shown, "not kept".

use content::Content;
use egui::{Color32, RichText};
use rules::drops::Dropped;

use crate::bag::{Bag, Catalogue, Received};
use crate::hud::{ACCENT, MUTED, TEXT};
use crate::input::{Button, Input};

const LOST: Color32 = Color32::from_rgb(240, 120, 110);

/// The team's prospecting, a percent: the world's base (`Settings::base_prospecting`). The
/// one place what raises it (equipment, creatures' passives) adds on, when they come.
pub fn team_prospecting(content: &Content) -> u16 {
    content.world().base_prospecting
}

/// One item that dropped: how many, and of them how many went into the Bag and how many
/// were thrown away for want of room.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub item: String,
    pub name: String,
    pub count: u32,
    pub kept: u32,
    pub lost: u32,
}

/// Something in the pocket that, thrown away, makes room: its slot and its name (with how
/// many it holds when more than one).
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub slot: usize,
    pub label: String,
}

/// What a battle left and what came of it: its lines, whether a Bag took them, those still
/// waiting for room (a line each, in order), what was thrown away to make room, and the
/// swap the prompt has picked.
#[derive(Clone, Debug, Default)]
pub struct Haul {
    pub lines: Vec<Line>,
    pub kept: bool,
    pub waiting: Vec<usize>,
    pub thrown: Vec<String>,
    pub pick: usize,
}

fn name_of(content: &Content, item: &str) -> String {
    content.items.get(item).map(|i| i.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| item.to_string())
}

impl Haul {
    /// The drops put into `bag` (none when there's no Bag: shown, not kept), one at a time;
    /// those that find no room wait for the prompt.
    pub fn take(content: &Content, dropped: &[Dropped], bag: Option<&mut Bag>) -> Haul {
        let mut haul = Haul { kept: bag.is_some(), ..Default::default() };
        for d in dropped {
            haul.lines.push(Line { item: d.item.clone(), name: name_of(content, &d.item), count: d.count, kept: 0, lost: 0 });
        }
        if let Some(bag) = bag {
            for (i, d) in dropped.iter().enumerate() {
                for _ in 0..d.count {
                    let cat = Catalogue::of(content).grown(bag);
                    match bag.receive(&cat, &d.item) {
                        Received::Kept | Received::Grew(_) => haul.lines[i].kept += 1,
                        Received::NoRoom(_) => haul.waiting.push(i),
                        Received::Unknown => haul.lines[i].lost += 1,
                    }
                }
            }
        }
        haul
    }

    /// Whether a prompt is still open.
    pub fn asking(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The item the prompt asks about, and its pocket.
    fn asked(&self, content: &Content) -> Option<(&Line, String)> {
        let line = &self.lines[*self.waiting.first()?];
        let cat = Catalogue::of(content);
        Some((line, cat.item(&line.item).map(|f| f.pocket.clone()).unwrap_or_default()))
    }

    /// What, thrown away, makes room for the item asked about: each kind in its pocket once
    /// (the first slot of it that does).
    pub fn swaps(&self, content: &Content, bag: &Bag) -> Vec<Swap> {
        let Some((line, pocket)) = self.asked(content) else { return vec![] };
        let cat = Catalogue::of(content).grown(bag);
        let Some(p) = bag.pocket(&pocket) else { return vec![] };
        let mut out: Vec<Swap> = vec![];
        let mut seen: Vec<&str> = vec![];
        for (i, s) in p.slots.iter().enumerate() {
            if seen.contains(&s.item.as_str()) {
                continue;
            }
            let mut tried = bag.clone();
            tried.remove_slot(&pocket, i);
            if tried.add(&cat, &line.item, 1) == 0 {
                seen.push(&s.item);
                let name = name_of(content, &s.item);
                out.push(Swap { slot: i, label: if s.count > 1 { format!("{name} x{}", s.count) } else { name } });
            }
        }
        out
    }

    /// The item asked about kept in place of `swap` (thrown away), and on to the next.
    pub fn swap(&mut self, content: &Content, bag: &mut Bag, swap: &Swap) {
        let Some((line, pocket)) = self.asked(content) else { return };
        let item = line.item.clone();
        let Some(gone) = bag.remove_slot(&pocket, swap.slot) else { return };
        let cat = Catalogue::of(content).grown(bag);
        if bag.add(&cat, &item, 1) == 0 {
            self.thrown.push(swap.label.clone());
            self.lines[self.waiting[0]].kept += 1;
        } else {
            // it didn't make room after all: the slot goes back, the item is thrown away
            bag.add(&cat, &gone.item, gone.count as u32);
            self.lines[self.waiting[0]].lost += 1;
        }
        self.next(content, bag);
    }

    /// The item asked about thrown away, and on to the next.
    pub fn discard(&mut self, content: &Content, bag: &mut Bag) {
        let Some(&i) = self.waiting.first() else { return };
        self.lines[i].lost += 1;
        self.next(content, bag);
    }

    /// The next waiting item; any that fits now (room made by what was thrown) goes in.
    fn next(&mut self, content: &Content, bag: &mut Bag) {
        self.waiting.remove(0);
        self.pick = 0;
        while let Some(&i) = self.waiting.first() {
            let cat = Catalogue::of(content).grown(bag);
            if bag.add(&cat, &self.lines[i].item, 1) != 0 {
                break;
            }
            self.lines[i].kept += 1;
            self.waiting.remove(0);
        }
    }

    /// For the checks: "item:count:kept:lost" by line, then "|" and the item asked about with
    /// its swaps' labels ("pebble_chip:Fur Tuft/Sprig"), when one is.
    pub fn hook(&self, content: &Content, bag: Option<&Bag>) -> String {
        let lines = self.lines.iter().map(|l| format!("{}:{}:{}:{}", l.item, l.count, l.kept, l.lost)).collect::<Vec<_>>().join(",");
        match (self.asked(content), bag) {
            (Some((line, _)), Some(bag)) => format!("{lines}|{}:{}", line.item, self.swaps(content, bag).iter().map(|s| s.label.as_str()).collect::<Vec<_>>().join("/")),
            _ => lines,
        }
    }

    /// The results screen's Drops: a line an item; with a Bag waiting, the prompt for the
    /// item that found no room (Up and Down pick what to throw away for it, A swaps, B throws
    /// the new one away; or click).
    pub fn ui(&mut self, ui: &mut egui::Ui, content: &Content, bag: Option<&mut Bag>, input: &Input, answer: bool) {
        if self.lines.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Drops").strong().color(TEXT));
        for l in &self.lines {
            let mut text = if l.count > 1 { format!("• {} x{}", l.name, l.count) } else { format!("• {}", l.name) };
            if !self.kept {
                text.push_str(" (not kept)");
            } else if l.lost > 0 {
                text.push_str(&format!(" ({} thrown away)", l.lost));
            }
            let colour = if !self.kept { MUTED } else if l.lost > 0 { LOST } else { TEXT };
            ui.label(RichText::new(text).color(colour).size(12.5));
        }
        if !self.thrown.is_empty() {
            ui.label(RichText::new(format!("Thrown away to make room: {}", self.thrown.join(", "))).color(MUTED).size(12.5));
        }
        let Some(bag) = bag else { return };
        let Some((line, pocket)) = self.asked(content) else { return };
        let pocket_name = content.world().bag.pocket(&pocket).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or(pocket);
        let name = line.name.clone();
        let swaps = self.swaps(content, bag);
        self.pick = self.pick.min(swaps.len().saturating_sub(1));
        ui.add_space(6.0);
        let mut chose: Option<Option<usize>> = None;
        egui::Frame::new().fill(Color32::from_rgb(34, 44, 64)).corner_radius(10.0).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new(format!("No room in {pocket_name} for {name}.")).strong().color(ACCENT));
            if swaps.is_empty() {
                ui.label(RichText::new("Nothing in it makes room when thrown away.").color(MUTED).size(12.5));
            } else {
                ui.label(RichText::new("Throw away one of these to keep it:").color(TEXT).size(12.5));
                for (k, s) in swaps.iter().enumerate() {
                    let text = RichText::new(&s.label).color(if k == self.pick { Color32::from_rgb(34, 34, 34) } else { TEXT });
                    let button = egui::Button::new(text).fill(if k == self.pick { ACCENT } else { Color32::from_rgb(52, 64, 88) });
                    if ui.add(button).clicked() {
                        chose = Some(Some(k));
                    }
                }
            }
            let discard = format!("Throw away {name} ({})", crate::title::button_label(Button::B));
            if ui.button(discard).clicked() {
                chose = Some(None);
            }
        });
        if answer {
            if input.pressed(Button::Down) && !swaps.is_empty() {
                self.pick = (self.pick + 1) % swaps.len();
            }
            if input.pressed(Button::Up) && !swaps.is_empty() {
                self.pick = (self.pick + swaps.len() - 1) % swaps.len();
            }
            if input.pressed(Button::A) && !swaps.is_empty() {
                chose = Some(Some(self.pick));
            }
            if input.pressed(Button::B) {
                chose = Some(None);
            }
        }
        match chose {
            Some(Some(k)) => self.swap(content, bag, &swaps[k]),
            Some(None) => self.discard(content, bag),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{BagSettings, Item, Pocket, Settings, Space};

    /// A tiny world: an Items pocket 2 by 1, a fur tuft and a pebble chip a cell each, a
    /// stone 2 by 1.
    fn content() -> Content {
        let mut c = Content::default();
        let item = |id: &str, name: &str, size: [u8; 2]| Item { id: id.into(), name: name.into(), pocket: "items".into(), size, stack: 1, source: "drop".into(), ..Default::default() };
        c.items.put(item("fur_tuft", "Fur Tuft", [1, 1]), Space::Content);
        c.items.put(item("pebble_chip", "Pebble Chip", [1, 1]), Space::Content);
        c.items.put(item("stone", "Stone", [2, 1]), Space::Content);
        let pockets = vec![Pocket { id: "items".into(), name: "Items".into(), cells: [2, 1], ..Default::default() }];
        c.settings.put(Settings { id: "world".into(), base_prospecting: 120, bag: BagSettings { pockets }, ..Default::default() }, Space::Content);
        c
    }

    fn dropped(item: &str, count: u32) -> Dropped {
        Dropped { item: item.into(), count }
    }

    /// Drops go into the Bag while there's room; the rest wait, and each is thrown away or
    /// kept in place of something that, gone, makes room (only those are offered).
    #[test]
    fn drops_fill_the_bag_and_ask_when_full() {
        let c = content();
        assert_eq!(team_prospecting(&c), 120, "the world's base");
        let mut bag = Bag::default();
        let mut haul = Haul::take(&c, &[dropped("fur_tuft", 2), dropped("pebble_chip", 2)], Some(&mut bag));
        assert_eq!((haul.lines[0].kept, haul.lines[1].kept, haul.waiting.clone()), (2, 0, vec![1, 1]));
        assert!(haul.asking());
        // the pocket's two fur tufts: one of them gone makes room; offered once
        let swaps = haul.swaps(&c, &bag);
        assert_eq!(swaps, vec![Swap { slot: 0, label: "Fur Tuft".into() }]);
        assert_eq!(haul.hook(&c, Some(&bag)), "fur_tuft:2:2:0,pebble_chip:2:0:0|pebble_chip:Fur Tuft");
        haul.swap(&c, &mut bag, &swaps[0]);
        assert_eq!((bag.count("fur_tuft"), bag.count("pebble_chip"), haul.thrown.clone()), (1, 1, vec!["Fur Tuft".to_string()]));
        assert_eq!((haul.lines[1].kept, haul.waiting.clone()), (1, vec![1]));
        // the second chip: thrown away
        haul.discard(&c, &mut bag);
        assert!(!haul.asking());
        assert_eq!((haul.lines[1].kept, haul.lines[1].lost, bag.count("pebble_chip")), (1, 1, 1));
        assert_eq!(haul.hook(&c, Some(&bag)), "fur_tuft:2:2:0,pebble_chip:2:1:1");
    }

    /// A big item: only what frees enough cells is offered (one chip gone leaves one cell, too
    /// few for the 2 by 1 stone); with nothing that does, only throwing it away.
    #[test]
    fn only_swaps_that_make_room_are_offered() {
        let c = content();
        let mut bag = Bag::default();
        let cat = Catalogue::of(&c);
        assert_eq!((bag.add(&cat, "fur_tuft", 1), bag.add(&cat, "pebble_chip", 1)), (0, 0));
        let mut haul = Haul::take(&c, &[dropped("stone", 1)], Some(&mut bag));
        assert!(haul.asking() && haul.swaps(&c, &bag).is_empty());
        haul.discard(&c, &mut bag);
        assert_eq!((haul.lines[0].lost, bag.count("stone"), bag.count("fur_tuft")), (1, 0, 1));
        // a stone in the pocket, a chip dropping: the stone gone makes room
        let mut bag = Bag::default();
        bag.add(&cat, "stone", 1);
        let mut haul = Haul::take(&c, &[dropped("pebble_chip", 1)], Some(&mut bag));
        let swaps = haul.swaps(&c, &bag);
        assert_eq!(swaps.len(), 1);
        haul.swap(&c, &mut bag, &swaps[0]);
        assert_eq!((bag.count("stone"), bag.count("pebble_chip"), haul.asking()), (0, 1, false));
    }

    /// No Bag (a Test battle): the drops shown, not kept, nothing asked.
    #[test]
    fn without_a_bag_nothing_is_kept_or_asked() {
        let c = content();
        let haul = Haul::take(&c, &[dropped("fur_tuft", 3)], None);
        assert!(!haul.kept && !haul.asking());
        assert_eq!((haul.lines[0].name.as_str(), haul.lines[0].kept), ("Fur Tuft", 0));
        assert_eq!(haul.hook(&c, None), "fur_tuft:3:0:0");
    }
}
