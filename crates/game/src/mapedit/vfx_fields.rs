//! The Visual effects panel's fields, for `vfx_edit.rs`: the system's user parameters (a panel
//! beside the graph: add, rename, type, default, range, an enum's names, delete; the namespaces
//! a module reads from, for reference) and the fields of the node picked on the canvas, laid
//! over its rows: a module's inputs (a constant of the catalogue's type within its bounds, or a
//! binding, from its "bind" menu: a user parameter or an attribute of its type that its lane can
//! read, a range, a curve over the particle's life), a handler's event and `from`, a renderer's
//! fields, and in the system's view the system's own duration, loop, seed and placement (and an
//! area's distribution, spacing, jitter and default size) and an emitter's particles and the
//! shared emitter it extends. Each hands back the change it asks for; a field still being dragged
//! or typed in says so (`Asked::ongoing`), and the panel makes the whole gesture one Undo step.

use std::collections::BTreeMap;

use content::{VfxBind, VfxInputDef, VfxLane, VfxNamespace, VfxParam, VfxPin, VfxSystem, VfxType, VFX_ATTRIBUTES, VFX_TYPES};
use egui::{Align, Layout, Pos2, Rect, RichText, UiBuilder};
use serde_json::{json, Number, Value};

use super::vfx_graph::{canvas, Graph, Item, HEADER, ROW};
use super::vfx_view::{self, Doc, Edit, ParamEdit, Place};
use super::{hint, mark};
use crate::platform;

/// A change a field asks for: what it is, its gesture's key (the field's), whether the field is
/// still being dragged or typed in.
pub(super) struct Asked {
    pub edit: Edit,
    pub key: String,
    pub ongoing: bool,
}

/// How near the canvas must be for the picked node's fields to be drawn over it.
pub(super) const FIELDS_ZOOM: f32 = 0.8;

fn going(ui: &egui::Ui, r: &egui::Response) -> bool {
    r.dragged() || r.has_focus() || ui.input(|i| i.pointer.any_down())
}

/// A colour as written ("#rrggbb", "#rrggbbaa" or four numbers), as the picker has it.
fn colour_of(v: &Value) -> [f32; 4] {
    if let Some(h) = v.as_str().and_then(|s| s.strip_prefix('#')).filter(|h| matches!(h.len(), 6 | 8)) {
        let byte = |k: usize| u8::from_str_radix(h.get(k..k + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
        return [byte(0), byte(2), byte(4), if h.len() == 8 { byte(6) } else { 1.0 }];
    }
    let n = |k: usize| v.get(k).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    [n(0), n(1), n(2), n(3)]
}

/// A colour as the editor writes it: "#rrggbb", with its alpha when it isn't whole.
fn hex_of(c: [f32; 4]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    if b(c[3]) == 255 { format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2])) } else { format!("#{:02x}{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]), b(c[3])) }
}

/// A line of text kept while it's typed in (egui's field needs it from one frame to the next):
/// what it is once it's left changed.
fn text_field(ui: &mut egui::Ui, key: &str, now: &str) -> Option<String> {
    let id = egui::Id::new(("vfx field text", key));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut text).id(id.with("edit")).desired_width(ui.available_width().max(40.0)));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    (r.lost_focus() && text != now).then_some(text)
}

/// A curve's points, `[age, value]`, edited in a menu: what they become, and whether one is still
/// being dragged.
fn curve(ui: &mut egui::Ui, v: &Value) -> Option<(Value, bool)> {
    let mut points = VfxBind::points(v).unwrap_or_default();
    let mut out = None;
    ui.menu_button(format!("{} points", points.len()), |ui| {
        let (mut changed, mut still, mut gone) = (false, false, None);
        egui::Grid::new("vfx curve points").show(ui, |ui| {
            ui.label("age");
            ui.label("value");
            ui.end_row();
            for (k, p) in points.iter_mut().enumerate() {
                let a = ui.add(egui::DragValue::new(&mut p[0]).speed(0.01).range(0.0..=1.0));
                let b = ui.add(egui::DragValue::new(&mut p[1]).speed(0.01));
                if ui.small_button("Remove").clicked() {
                    gone = Some(k);
                }
                changed |= a.changed() || b.changed();
                still |= going(ui, &a) || going(ui, &b);
                ui.end_row();
            }
        });
        if let Some(k) = gone {
            points.remove(k);
            changed = true;
        }
        if points.len() < content::VFX_MAX_CURVE_POINTS && ui.button("Add a point").clicked() {
            let last = points.last().copied().unwrap_or([0.0, 1.0]);
            points.push([(last[0] + 0.25).min(1.0), last[1]]);
            changed = true;
        }
        if changed {
            out = Some((json!(points), still));
        }
    });
    out
}

/// A constant of `pin`'s type edited (`range`: its bounds; `names`: an enum's): what it becomes,
/// and whether it's still being dragged or typed in.
fn constant(ui: &mut egui::Ui, key: &str, pin: VfxPin, v: &Value, range: Option<[f64; 2]>, names: &[&str]) -> Option<(Value, bool)> {
    match pin {
        VfxPin::Of(t @ (VfxType::Float | VfxType::Int)) => {
            let int = t == VfxType::Int;
            let mut x = v.as_f64().unwrap_or(0.0);
            let mut d = egui::DragValue::new(&mut x).speed(if int { 0.2 } else { 0.01 });
            if let Some([lo, hi]) = range {
                d = d.range(lo..=hi);
            }
            if int {
                d = d.fixed_decimals(0);
            }
            let r = ui.add(d);
            r.changed().then(|| (if int { json!(x.round() as i64) } else { json!(x) }, going(ui, &r)))
        }
        VfxPin::Of(VfxType::Bool) => {
            let mut b = v.as_bool().unwrap_or(false);
            ui.checkbox(&mut b, "").changed().then(|| (json!(b), false))
        }
        VfxPin::Of(t @ (VfxType::Vec2 | VfxType::Vec3)) => {
            let n = if t == VfxType::Vec2 { 2 } else { 3 };
            let mut xs: Vec<f64> = (0..n).map(|k| v.get(k).and_then(Value::as_f64).unwrap_or(0.0)).collect();
            let (mut changed, mut still) = (false, false);
            for x in xs.iter_mut() {
                let r = ui.add(egui::DragValue::new(x).speed(0.01));
                changed |= r.changed();
                still |= going(ui, &r);
            }
            changed.then(|| (json!(xs), still))
        }
        VfxPin::Of(VfxType::Color) => {
            let mut c = colour_of(v);
            let r = ui.color_edit_button_rgba_unmultiplied(&mut c);
            r.changed().then(|| (json!(hex_of(c)), ui.input(|i| i.pointer.any_down())))
        }
        VfxPin::Of(VfxType::Enum) | VfxPin::Choice(_) => {
            let names: Vec<&str> = if let VfxPin::Choice(n) = pin { n.to_vec() } else { names.to_vec() };
            let now = v.as_str().unwrap_or("");
            let mut out = None;
            egui::ComboBox::from_id_salt(("vfx choice", key)).selected_text(now).width(ui.available_width().max(60.0)).show_ui(ui, |ui| {
                for n in names {
                    if ui.selectable_label(n == now, n).clicked() {
                        out = Some((json!(n), false));
                    }
                }
            });
            out
        }
        VfxPin::Curve => curve(ui, v),
        VfxPin::Event | VfxPin::Attr => text_field(ui, key, v.as_str().unwrap_or("")).map(|t| (json!(t), false)),
    }
}

/// An input's binding menu: a constant (its default), unwritten, one of the system's user
/// parameters or an attribute of its type that its lane can read, a range, a curve over the
/// particle's life. What it's set to.
fn bind_menu(ui: &mut egui::Ui, def: &VfxInputDef, lane: VfxLane, user: &BTreeMap<String, VfxParam>, now: Option<&Value>) -> Option<Option<Value>> {
    let mut out = None;
    let wants = match def.pin {
        VfxPin::Of(t) => Some(t),
        VfxPin::Choice(_) => Some(VfxType::Enum),
        _ => None,
    };
    let fits = |t: VfxType| wants.is_some_and(|w| w == t || (w == VfxType::Float && t == VfxType::Int));
    if ui.button("A constant").clicked() {
        out = Some(Some(def.default_value().unwrap_or(json!(0))));
    }
    if ui.button("Unwritten: its default").clicked() {
        out = Some(None);
    }
    if wants.is_some() {
        ui.menu_button("A user parameter", |ui| {
            let mut any = false;
            for (name, _) in user.iter().filter(|(_, p)| p.kind().is_some_and(fits)) {
                any = true;
                let r = ui.button(format!("User.{name}"));
                mark(&format!("uiVfxBindUser_{name}"), &r);
                if r.clicked() {
                    out = Some(Some(json!({ "user": name })));
                }
            }
            if !any {
                hint(ui, "None of its type: add one under Parameters.");
            }
        });
        ui.menu_button("An attribute", |ui| {
            for a in VFX_ATTRIBUTES.iter().filter(|a| fits(a.ty) && VfxNamespace::split(a.name).is_some_and(|(ns, _)| ns != VfxNamespace::User && ns.readable_in(lane))) {
                if ui.button(a.name).clicked() {
                    out = Some(Some(json!({ "attr": a.name })));
                }
            }
        });
    }
    if matches!(def.pin, VfxPin::Of(VfxType::Float | VfxType::Int)) {
        let d = now.and_then(Value::as_f64).or_else(|| def.default_value().and_then(|v| v.as_f64())).unwrap_or(0.0);
        if ui.button("A range (each particle draws its own)").clicked() {
            out = Some(Some(json!({ "range": [d, d] })));
        }
        if lane.is_particle() && ui.button("A curve over its life").clicked() {
            out = Some(Some(json!({ "curve": [[0.0, d], [1.0, d]] })));
        }
    }
    if out.is_some() {
        ui.close();
    }
    out
}

/// A module's input: its constant, or what it's bound to, then its "bind" menu.
fn input_field(ui: &mut egui::Ui, key: &str, def: &VfxInputDef, lane: VfxLane, user: &BTreeMap<String, VfxParam>, v: Option<&Value>) -> Option<(Option<Value>, bool)> {
    let mut out = None;
    match v.map(VfxBind::read) {
        Some(Ok(VfxBind::Range([a, b]))) => {
            let (mut a, mut b) = (a, b);
            let ra = ui.add(egui::DragValue::new(&mut a).speed(0.01));
            let rb = ui.add(egui::DragValue::new(&mut b).speed(0.01));
            if ra.changed() || rb.changed() {
                out = Some((Some(json!({ "range": [a, b] })), going(ui, &ra) || going(ui, &rb)));
            }
        }
        Some(Ok(VfxBind::Curve(_))) => {
            if let Some((c, still)) = curve(ui, v.and_then(|v| v.get("curve")).unwrap_or(&Value::Null)) {
                out = Some((Some(json!({ "curve": c })), still));
            }
        }
        Some(Ok(VfxBind::Const(c))) => out = constant(ui, key, def.pin, &c, def.range, &[]).map(|(v, still)| (Some(v), still)),
        None => out = constant(ui, key, def.pin, &def.default_value().unwrap_or(Value::Null), def.range, &[]).map(|(v, still)| (Some(v), still)),
        // bound to a name (or written wrong): what it says
        Some(_) => {
            ui.label(RichText::new(v.map(vfx_view::says).unwrap_or_default()).color(egui::Color32::from_rgb(150, 210, 160)));
        }
    }
    if !matches!(def.pin, VfxPin::Event | VfxPin::Attr) {
        let r = ui.menu_button("bind", |ui| bind_menu(ui, def, lane, user, v));
        mark(&canvas::mark_name(&format!("uiVfxBind_{key}")), &r.response);
        if let Some(Some(set)) = r.inner {
            out = Some((set, false));
        }
    }
    out
}

/// A renderer's field, typed by what it is.
fn renderer_field(ui: &mut egui::Ui, key: &str, field: &str, v: Option<&Value>) -> Option<(Option<Value>, bool)> {
    let (pin, range, names): (VfxPin, Option<[f64; 2]>, &[&str]) = match field {
        "texture" => (VfxPin::Attr, None, &[]),
        "blend" => (VfxPin::Of(VfxType::Enum), None, &content::VFX_BLENDS),
        "facing" => (VfxPin::Of(VfxType::Enum), None, &content::VFX_FACINGS),
        "pixel_style" => (VfxPin::Of(VfxType::Enum), None, &content::VFX_PIXEL_STYLES),
        "kind" => (VfxPin::Of(VfxType::Enum), None, &content::VFX_LIGHT_KINDS),
        "shape" => (VfxPin::Of(VfxType::Enum), None, &content::FX_SHAPES),
        "glow" => (VfxPin::Of(VfxType::Float), Some([0.0, 4.0]), &[]),
        "soft" | "intensity" | "range" => (VfxPin::Of(VfxType::Float), Some([0.0, 64.0]), &[]),
        "lit" | "pixelated" | "night_only" => (VfxPin::Of(VfxType::Bool), None, &[]),
        "color" => (VfxPin::Of(VfxType::Color), None, &[]),
        _ => return None,
    };
    let now = v.cloned().unwrap_or(match pin {
        VfxPin::Of(VfxType::Color) => json!("#ffffff"),
        VfxPin::Of(VfxType::Float) => json!(0.0),
        _ => Value::Null,
    });
    constant(ui, key, pin, &now, range, names).map(|(v, still)| (Some(v).filter(|v| v.as_str() != Some("")), still))
}

/// The fields of the node picked on the canvas (one, not dimmed, the canvas at `FIELDS_ZOOM` or
/// closer), laid over its rows (`outer`: the canvas, as `canvas::show` drew it): what they ask.
pub(super) fn node_fields(ui: &mut egui::Ui, outer: Rect, view: &canvas::View, graph: &Graph, doc: &Doc, place: &Place, shared: &[String]) -> Vec<Asked> {
    let mut out = vec![];
    let picked: Vec<&Item> = view.selected.iter().collect();
    let [Item::Node(id)] = picked[..] else { return out };
    let Some(n) = graph.node(id).filter(|n| !n.ghost && view.zoom >= FIELDS_ZOOM) else { return out };
    let user = match doc {
        Doc::System(s) => s.user.clone(),
        Doc::Emitter(_) => BTreeMap::new(),
    };
    let module = vfx_view::module_of(doc, place, id);
    let entry = vfx_view::entry_json(doc, place, id);
    // the system's own node, an emitter's box: their fields
    let own = match (place, doc) {
        (Place::System, Doc::System(s)) if id == vfx_view::SYSTEM || s.emitter(id).is_some() => Some(s),
        _ => None,
    };
    if module.is_none() && entry.is_none() && own.is_none() {
        return out;
    }
    let screen = |p: Pos2| outer.min + view.pan + p.to_vec2() * view.zoom;
    let r = n.rect();
    for (i, row) in n.rows.iter().enumerate() {
        let top = r.min.y + HEADER + ROW * i as f32;
        let area = Rect::from_min_max(screen(Pos2::new(r.min.x + r.width() * 0.42, top + 1.0)), screen(Pos2::new(r.max.x - 10.0, top + ROW - 1.0)));
        if !outer.contains_rect(area) {
            continue;
        }
        let input = row.label.as_str();
        let key = format!("{id}.{input}");
        let mut f = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        f.spacing_mut().interact_size = egui::vec2(32.0, area.height());
        f.spacing_mut().item_spacing.x = 3.0;
        if let Some(s) = own {
            if let Some((value, ongoing)) = own_field(&mut f, &key, s, id, input, shared) {
                out.push(Asked { edit: Edit::SetField { node: id.clone(), field: input.to_string(), value }, key: key.clone(), ongoing });
            }
            if !f.min_rect().is_negative() && f.min_rect().width() > 0.0 {
                let at = Pos2::new(f.min_rect().left() + 8.0, area.center().y);
                platform::set_hook(&canvas::mark_name(&format!("uiVfxField_{key}")), &format!("{:.0},{:.0}", at.x, at.y));
            }
            continue;
        }
        let asked = match (&module, &entry) {
            (Some((lane, m)), _) => match m.def().and_then(|d| d.input(input)) {
                Some(def) => input_field(&mut f, &key, def, *lane, &user, m.inputs.get(input)),
                None => continue,
            },
            (None, Some(e)) if id.starts_with("on/") && matches!(input, "event" | "from") => text_field(&mut f, &key, e.get(input).and_then(Value::as_str).unwrap_or("")).map(|t| (Some(json!(t)), false)),
            (None, Some(e)) if id.starts_with("renderers/") => renderer_field(&mut f, &key, input, e.get(input)),
            _ => continue,
        };
        // (its mark on its first control, for the checks to press)
        let at = Pos2::new(f.min_rect().left() + 8.0, area.center().y);
        platform::set_hook(&canvas::mark_name(&format!("uiVfxField_{key}")), &format!("{:.0},{:.0}", at.x, at.y));
        if let Some((value, ongoing)) = asked {
            out.push(Asked { edit: Edit::SetInput { node: id.clone(), input: input.to_string(), value }, key, ongoing });
        }
    }
    out
}

/// A field of the system's own node (its duration, loop, seed, placement and an area's
/// distribution, spacing, jitter and default size) or of an emitter's box (its particles, the
/// shared emitter it extends, from those there are).
fn own_field(ui: &mut egui::Ui, key: &str, s: &VfxSystem, node: &str, field: &str, shared: &[String]) -> Option<(Value, bool)> {
    let least = vfx_view::AREA_LEAST;
    match (s.emitter(node), field) {
        (None, "duration") => constant(ui, key, VfxPin::Of(VfxType::Float), &json!(s.duration), Some([0.0, content::VFX_MAX_SECONDS]), &[]),
        (None, "loop") => constant(ui, key, VfxPin::Of(VfxType::Bool), &json!(s.looping), None, &[]),
        (None, "seed") => constant(ui, key, VfxPin::Of(VfxType::Int), &json!(s.seed), Some([0.0, u32::MAX as f64]), &[]),
        (None, "placement") => constant(ui, key, VfxPin::Of(VfxType::Enum), &json!(if s.placement.is_empty() { "point" } else { s.placement.as_str() }), None, &content::VFX_PLACEMENTS),
        (None, "distribute") => constant(ui, key, VfxPin::Of(VfxType::Enum), &json!(s.area.distribution()), None, &content::VFX_DISTRIBUTIONS),
        (None, "spacing") => constant(ui, key, VfxPin::Of(VfxType::Float), &json!(s.area.spacing), Some([least, f64::MAX]), &[]),
        (None, "jitter") => constant(ui, key, VfxPin::Of(VfxType::Float), &json!(s.area.jitter), Some([0.0, 1.0]), &[]),
        (None, "size") => constant(ui, key, VfxPin::Of(VfxType::Vec2), &json!(s.area.size), None, &[]),
        (Some(e), "particles") => constant(ui, key, VfxPin::Of(VfxType::Int), &json!(e.max_particles.unwrap_or(0)), Some([1.0, content::VFX_MAX_PARTICLES_EMITTER as f64]), &[]),
        (Some(e), "extends") => {
            let mut out = None;
            egui::ComboBox::from_id_salt(("vfx extends", key)).selected_text(if e.extends.is_empty() { "nothing" } else { e.extends.as_str() }).width(ui.available_width().max(60.0)).show_ui(ui, |ui| {
                for to in std::iter::once("").chain(shared.iter().map(String::as_str)) {
                    if ui.selectable_label(e.extends == to, if to.is_empty() { "nothing" } else { to }).clicked() {
                        out = Some((json!(to), false));
                    }
                }
            });
            out
        }
        _ => None,
    }
}

/// A parameter of another type: its default that type's, no range, an enum's first names.
fn retyped(p: &VfxParam, ty: &str) -> VfxParam {
    let (default, values) = match ty {
        "int" => (json!(1), vec![]),
        "bool" => (json!(false), vec![]),
        "vec2" => (json!([0.0, 0.0]), vec![]),
        "vec3" => (json!([0.0, 0.0, 0.0]), vec![]),
        "color" => (json!("#ffffff"), vec![]),
        "enum" => (json!("a"), vec!["a".to_string(), "b".to_string()]),
        _ => (json!(1.0), vec![]),
    };
    VfxParam { ty: ty.to_string(), default, min: None, max: None, values, extra: p.extra.clone() }
}

fn number(x: f64, int: bool) -> Option<Number> {
    if int { Some(Number::from(x.round() as i64)) } else { Number::from_f64(x) }
}

/// The system's user parameters, to add, rename, retype, give a default, a range or an enum's
/// names, and delete; under them the namespaces a module reads from. `typing` keeps a name being
/// typed. What they ask.
pub(super) fn params(ui: &mut egui::Ui, s: &VfxSystem, typing: &mut Option<(String, String)>) -> Vec<Asked> {
    let mut out = vec![];
    let ask = |edit: ParamEdit, key: String, ongoing: bool| Asked { edit: Edit::Param(edit), key, ongoing };
    ui.horizontal(|ui| {
        ui.label(RichText::new("PARAMETERS").size(10.5).color(egui::Color32::from_gray(160)));
        let r = ui.small_button("Add").on_hover_text("A user parameter: what a clip, or a system nesting this one, may set");
        mark("uiVfxParamAdd", &r);
        if r.clicked() {
            out.push(ask(ParamEdit::Add, "param add".into(), false));
        }
    });
    if s.user.is_empty() {
        hint(ui, "None yet. An input reads one when it's bound to it (the field's bind menu).");
    }
    for (name, p) in &s.user {
        egui::Frame::new().stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(64))).corner_radius(4.0).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                // its name, renamed when the field is left
                let mut text = match typing.as_ref() {
                    Some((n, t)) if n == name => t.clone(),
                    _ => name.clone(),
                };
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0));
                mark(&format!("uiVfxParamName_{name}"), &r);
                if r.has_focus() {
                    *typing = Some((name.clone(), text.clone()));
                }
                if r.lost_focus() {
                    if text != *name {
                        out.push(ask(ParamEdit::Rename(name.clone(), text.clone()), format!("param name {name}"), false));
                    }
                    *typing = None;
                }
                let mut ty = p.ty.clone();
                egui::ComboBox::from_id_salt(("vfx param type", name)).selected_text(&ty).width(56.0).show_ui(ui, |ui| {
                    for t in VFX_TYPES {
                        ui.selectable_value(&mut ty, t.to_string(), t);
                    }
                });
                if ty != p.ty {
                    out.push(ask(ParamEdit::Set(name.clone(), retyped(p, &ty)), format!("param type {name}"), false));
                }
                let r = ui.small_button("Delete").on_hover_text("Taken out (not while an input reads it)");
                mark(&format!("uiVfxParamDelete_{name}"), &r);
                if r.clicked() {
                    out.push(ask(ParamEdit::Delete(name.clone()), format!("param delete {name}"), false));
                }
            });
            let Some(kind) = p.kind() else { return };
            let names: Vec<&str> = p.values.iter().map(String::as_str).collect();
            ui.horizontal(|ui| {
                ui.label("default");
                let range = match p.limits() {
                    (Some(a), Some(b)) => Some([a, b]),
                    _ => None,
                };
                if let Some((v, still)) = constant(ui, &format!("param {name}"), VfxPin::Of(kind), &p.default, range, &names) {
                    out.push(ask(ParamEdit::Set(name.clone(), VfxParam { default: v, ..p.clone() }), format!("param default {name}"), still));
                }
            });
            match kind {
                VfxType::Float | VfxType::Int => {
                    let int = kind == VfxType::Int;
                    ui.horizontal(|ui| {
                        let (lo, hi) = p.limits();
                        let mut bounded = lo.is_some() || hi.is_some();
                        if ui.checkbox(&mut bounded, "from").changed() {
                            let (min, max) = if bounded { (number(0.0, int), number(10.0, int)) } else { (None, None) };
                            out.push(ask(ParamEdit::Set(name.clone(), VfxParam { min, max, ..p.clone() }), format!("param range {name}"), false));
                        }
                        if bounded {
                            let (mut a, mut b) = (lo.unwrap_or(0.0), hi.unwrap_or(10.0));
                            let ra = ui.add(egui::DragValue::new(&mut a).speed(0.05));
                            ui.label("to");
                            let rb = ui.add(egui::DragValue::new(&mut b).speed(0.05));
                            if ra.changed() || rb.changed() {
                                out.push(ask(ParamEdit::Set(name.clone(), VfxParam { min: number(a, int), max: number(b, int), ..p.clone() }), format!("param range {name}"), going(ui, &ra) || going(ui, &rb)));
                            }
                        }
                    });
                }
                VfxType::Enum => {
                    ui.horizontal(|ui| {
                        ui.label("names");
                        if let Some(t) = text_field(ui, &format!("param names {name}"), &p.values.join(", ")) {
                            let values: Vec<String> = t.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect();
                            out.push(ask(ParamEdit::Set(name.clone(), VfxParam { values, ..p.clone() }), format!("param names {name}"), false));
                        }
                    });
                }
                _ => {}
            }
        });
    }
    ui.add_space(6.0);
    egui::CollapsingHeader::new("Namespaces").id_salt("vfx namespaces").default_open(false).show(ui, |ui| {
        for ns in VfxNamespace::ALL {
            let reads = match ns {
                VfxNamespace::System => "read in every lane",
                VfxNamespace::Emitter => "read in an emitter's lanes",
                VfxNamespace::Particle => "read in the particle lanes",
                VfxNamespace::User => "the parameters above, read in every lane",
                VfxNamespace::Engine => "set by the game, read in every lane",
            };
            ui.label(RichText::new(format!("{}.", ns.name())).strong());
            hint(ui, reads);
            for a in VFX_ATTRIBUTES.iter().filter(|a| VfxNamespace::split(a.name).is_some_and(|(n, _)| n == ns)) {
                ui.label(RichText::new(format!("{} ({})", a.name, a.ty.name())).monospace().size(11.0));
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapedit::vfx_view::view;

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0))
    }

    fn run(ctx: &egui::Context, events: Vec<egui::Event>, add: &mut dyn FnMut(&mut egui::Ui)) {
        platform::clear_hooks();
        let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen()), ..Default::default() }, |ui| add(ui));
        out.textures_delta.clear();
    }

    fn marked(name: &str) -> Pos2 {
        let at = platform::hook(name).unwrap_or_else(|| panic!("{name} isn't drawn"));
        let (x, y) = at.split_once(',').unwrap();
        Pos2::new(x.parse().unwrap(), y.parse().unwrap())
    }

    fn press(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    fn fields(ctx: &egui::Context, v: &canvas::View, g: &Graph, doc: &Doc, place: &Place, events: Vec<egui::Event>) -> Vec<Asked> {
        let mut asked = vec![];
        run(ctx, events, &mut |ui| asked = node_fields(ui, screen(), v, g, doc, place, &[]));
        asked
    }

    fn system() -> VfxSystem {
        serde_json::from_value(json!({
            "id": "puff", "duration": 1.0,
            "user": { "Rate": { "type": "float", "default": 4.0 } },
            "emitters": [{ "id": "e", "max_particles": 8, "update": [{ "id": "m1", "module": "spawn_rate", "per_second": 5.0 }] }]
        }))
        .unwrap()
    }

    /// The module picked: its fields over its rows, each with its bind menu; a checkbox pressed
    /// writes its input (one change, done); far out, or two picked, there are none.
    #[test]
    fn a_picked_modules_fields_lie_over_its_rows_and_set_its_inputs() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let (doc, place) = (Doc::System(system()), Place::Emitter("e".into()));
        let g = view(&doc, &place, &content::Content::default());
        let mut v = canvas::View::default();
        (v.pan, v.zoom) = (egui::vec2(300.0, 40.0), 1.0);
        v.selected = [Item::Node("update/m1".into())].into();
        fields(&ctx, &v, &g, &doc, &place, vec![]);
        fields(&ctx, &v, &g, &doc, &place, vec![]);
        assert!(platform::hook("uiVfxField_update_m1.per_second").is_some() && platform::hook("uiVfxBind_update_m1.per_second").is_some());
        let at = marked("uiVfxField_update_m1.while");
        let n = g.node("update/m1").unwrap().rect();
        assert!(at.y > 40.0 + n.min.y + HEADER && at.y < 40.0 + n.max.y, "over its row");
        assert!(fields(&ctx, &v, &g, &doc, &place, vec![egui::Event::PointerMoved(at), press(at, true)]).is_empty());
        let asked = fields(&ctx, &v, &g, &doc, &place, vec![press(at, false)]);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].edit, Edit::SetInput { node: "update/m1".into(), input: "while".into(), value: Some(json!(false)) });
        assert!(!asked[0].ongoing);
        v.zoom = 0.5;
        fields(&ctx, &v, &g, &doc, &place, vec![]);
        assert!(platform::hook("uiVfxField_update_m1.while").is_none(), "too far out to edit over it");
        v.zoom = 1.0;
        v.selected.insert(Item::Node("update".into()));
        fields(&ctx, &v, &g, &doc, &place, vec![]);
        assert!(platform::hook("uiVfxField_update_m1.while").is_none(), "two picked");
    }

    /// The System node picked: its placement has a field; an area's distribution, spacing, jitter
    /// (jittered and edge only) and size have theirs, a point system shows none; a field set asks
    /// for its field on the System node.
    #[test]
    fn the_system_nodes_placement_fields_lie_over_its_rows() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let place = Place::System;
        let mut v = canvas::View::default();
        (v.pan, v.zoom) = (egui::vec2(300.0, 40.0), 1.0);
        v.selected = [Item::Node(vfx_view::SYSTEM.into())].into();
        let drawn = |s: &VfxSystem| {
            let doc = Doc::System(s.clone());
            let g = view(&doc, &place, &content::Content::default());
            fields(&ctx, &v, &g, &doc, &place, vec![]);
            fields(&ctx, &v, &g, &doc, &place, vec![]);
            ["placement", "distribute", "spacing", "jitter", "size"].map(|f| platform::hook(&format!("uiVfxField_System.{f}")).is_some())
        };
        let mut s = system();
        assert_eq!(drawn(&s), [true, false, false, false, false], "a point system");
        s.placement = "area".into();
        assert_eq!(drawn(&s), [true, true, true, false, true], "a random area: no jitter");
        s.area.distribute = "edge".into();
        assert_eq!(drawn(&s), [true, true, true, true, true]);
        // the loop's box ticked asks for the System node's loop
        let doc = Doc::System(s.clone());
        let g = view(&doc, &place, &content::Content::default());
        let at = marked("uiVfxField_System.loop");
        fields(&ctx, &v, &g, &doc, &place, vec![egui::Event::PointerMoved(at), press(at, true)]);
        let asked = fields(&ctx, &v, &g, &doc, &place, vec![press(at, false)]);
        assert_eq!(asked.iter().map(|a| a.edit.clone()).collect::<Vec<_>>(), [Edit::SetField { node: vfx_view::SYSTEM.into(), field: "loop".into(), value: json!(true) }]);
    }

    /// The parameters panel: Add and Delete ask for theirs; the namespaces are under it.
    #[test]
    fn the_parameters_panel_asks_to_add_and_delete() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let s = system();
        let mut typing = None;
        let panel = |typing: &mut Option<(String, String)>, events| {
            let mut asked = vec![];
            run(&ctx, events, &mut |ui| asked = params(ui, &s, typing));
            asked
        };
        panel(&mut typing, vec![]);
        assert!(platform::hook("uiVfxParamName_Rate").is_some());
        for (mark, want) in [("uiVfxParamAdd", ParamEdit::Add), ("uiVfxParamDelete_Rate", ParamEdit::Delete("Rate".into()))] {
            let at = marked(mark);
            panel(&mut typing, vec![egui::Event::PointerMoved(at), press(at, true)]);
            let asked = panel(&mut typing, vec![press(at, false)]);
            assert_eq!(asked.iter().map(|a| a.edit.clone()).collect::<Vec<_>>(), [Edit::Param(want)]);
            panel(&mut typing, vec![]);
        }
    }
}
