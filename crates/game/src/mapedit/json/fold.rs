//! Folding the JSON panel's text: the objects and arrays that span several lines, found by
//! a scan of the lines of a file as `content::to_text` writes it (2-space indents; a
//! multi-line object or array opens with `{` or `[` ending its line and closes with `}` or
//! `]` alone, plus its comma, at the same indent; everything else is one value a line), the
//! text shown with some of them folded to one placeholder line each, and the way back: the
//! shown text as it was typed into, with every folded span's lines put back in place of its
//! placeholder. The panel keeps the whole text; only what the box shows is folded.

use std::collections::BTreeSet;

/// An object or array that spans several lines of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::mapedit) struct Span {
    /// where it is in the record: `props`, `props[2]`, `props[2].at`, `terrain[3]`; the whole
    /// file's own object is `""`
    pub path: String,
    /// its first line (the one its `{` or `[` ends) and its last (its `}` or `]`), 0-based
    pub lines: (usize, usize),
    /// how many values it holds (the fields of an object, the items of an array)
    pub count: usize,
    /// an object (`{`), else an array (`[`)
    pub object: bool,
    /// its key as written, `"terrain"`, when it is an object's field
    key: Option<String>,
    /// its indent, in characters
    indent: usize,
    /// its closing line ends with a comma
    comma: bool,
}

impl Span {
    /// The one line that stands for it folded: its indent, key, opener, how much it holds,
    /// closer and comma, as `  "terrain": [ … 64 items ],`.
    pub fn placeholder(&self) -> String {
        let (open, close, what) = if self.object {
            ('{', '}', "field")
        } else {
            ('[', ']', "item")
        };
        let s = if self.count == 1 { "" } else { "s" };
        let key = self
            .key
            .as_ref()
            .map(|k| format!("{k}: "))
            .unwrap_or_default();
        format!(
            "{}{key}{open} … {} {what}{s} {close}{}",
            " ".repeat(self.indent),
            self.count,
            if self.comma { "," } else { "" }
        )
    }
}

/// What a line of the text is, by its shape.
enum Line<'a> {
    /// `{`, `[`, `"key": {` or `"key": [`: an object or array that goes on below
    Open { key: Option<&'a str>, object: bool },
    /// `}`, `]`, `},` or `],`: the end of one
    Close { comma: bool },
    /// a value on one line (a field, an item), or the blank last line
    Other,
}

/// The JSON string that starts `s`, with its quotes: `"terrain"` of `"terrain": [`.
fn key_of(s: &str) -> Option<&str> {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some(&s[..=i]),
            _ => escaped = false,
        }
    }
    None
}

fn classify(line: &str) -> Line<'_> {
    let t = line.trim_start();
    match t {
        "{" | "[" => Line::Open {
            key: None,
            object: t == "{",
        },
        "}" | "]" => Line::Close { comma: false },
        "}," | "]," => Line::Close { comma: true },
        // (`"seed": 3`, a last field with a one-character value, is as long: the opener
        // itself is what tells them apart)
        _ if t.starts_with('"') => match key_of(t) {
            Some(key) if matches!(&t[key.len()..], ": {" | ": [") => Line::Open {
                key: Some(key),
                object: t.ends_with('{'),
            },
            _ => Line::Other,
        },
        _ => Line::Other,
    }
}

/// Every object and array of the text that spans several lines, in the order of their
/// first lines (so an outer one comes before what it holds).
pub(in crate::mapedit) fn spans(text: &str) -> Vec<Span> {
    struct Open {
        span: Span,
        path: String,
    }
    let mut out = vec![];
    let mut stack: Vec<Open> = vec![];
    for (i, line) in text.split('\n').enumerate() {
        match classify(line) {
            Line::Open { key, object } => {
                let path = match stack.last_mut() {
                    None => String::new(),
                    Some(parent) => {
                        let at = parent.span.count;
                        parent.span.count += 1;
                        match key {
                            Some(k) => {
                                let k: String = serde_json::from_str(k).unwrap_or_default();
                                if parent.path.is_empty() {
                                    k
                                } else {
                                    format!("{}.{k}", parent.path)
                                }
                            }
                            None => format!("{}[{at}]", parent.path),
                        }
                    }
                };
                stack.push(Open {
                    span: Span {
                        path: path.clone(),
                        lines: (i, i),
                        count: 0,
                        object,
                        key: key.map(str::to_string),
                        indent: line.len() - line.trim_start().len(),
                        comma: false,
                    },
                    path,
                });
            }
            Line::Close { comma } => {
                if let Some(mut open) = stack.pop() {
                    open.span.lines.1 = i;
                    open.span.comma = comma;
                    out.push(open.span);
                }
            }
            Line::Other => {
                if let Some(parent) = stack.last_mut() {
                    if !line.trim().is_empty() {
                        parent.span.count += 1;
                    }
                }
            }
        }
    }
    out.sort_by_key(|s| s.lines.0);
    out
}

/// A span shown folded: its placeholder line and the lines it stands for, as the whole text
/// has them. The box's text is read back from these, in order, never from what the typing
/// made of the paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::mapedit) struct Block {
    /// the span's path when it was folded
    pub path: String,
    /// the one line the box shows for it
    pub placeholder: String,
    /// its first line in the whole text it was made from
    pub at: usize,
    /// its lines, the opener through the closer
    pub lines: Vec<String>,
}

/// A line of the shown text that opens a span: where the gutter puts its arrow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::mapedit) struct Arrow {
    /// the line of the shown text, 0-based
    pub line: usize,
    /// the span's path
    pub path: String,
    /// shown folded (a placeholder line), else open
    pub folded: bool,
}

/// The text as the box shows it, and its arrows.
pub(in crate::mapedit) struct View {
    /// every folded span one placeholder line, the rest as it is
    pub text: String,
    /// one for each span whose first line is shown (not inside a folded one), in order
    pub arrows: Vec<Arrow>,
    /// how many spans are shown folded
    pub folded: usize,
    /// the spans shown folded, in order: what `unshow` reads the box back with
    pub blocks: Vec<Block>,
}

/// The text as the box shows it: every folded span one placeholder line, the rest as it is.
/// With nothing folded, or nothing that spans several lines, it is the text itself.
pub(in crate::mapedit) fn view(text: &str, folded: &BTreeSet<String>) -> View {
    let all = spans(text);
    let mut folds: Vec<&Span> = vec![];
    for s in &all {
        if folded.contains(&s.path)
            && !folds
                .last()
                .is_some_and(|o| o.lines.0 <= s.lines.0 && s.lines.1 <= o.lines.1)
        {
            folds.push(s);
        }
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::with_capacity(lines.len());
    // the shown line of each line of the text that is shown (a folded span's first line is
    // its placeholder's)
    let mut shown_at = vec![usize::MAX; lines.len()];
    let mut i = 0;
    let mut next = folds.iter().peekable();
    while i < lines.len() {
        shown_at[i] = out.len();
        match next.peek() {
            Some(f) if f.lines.0 == i => {
                out.push(f.placeholder());
                i = f.lines.1 + 1;
                next.next();
            }
            _ => {
                out.push(lines[i].to_string());
                i += 1;
            }
        }
    }
    let arrows = all
        .iter()
        .filter(|s| shown_at[s.lines.0] != usize::MAX)
        .map(|s| Arrow {
            line: shown_at[s.lines.0],
            path: s.path.clone(),
            folded: folds.iter().any(|f| f.path == s.path),
        })
        .collect();
    let blocks = folds
        .iter()
        .map(|f| Block {
            path: f.path.clone(),
            placeholder: f.placeholder(),
            at: f.lines.0,
            lines: lines[f.lines.0..=f.lines.1]
                .iter()
                .map(|l| l.to_string())
                .collect(),
        })
        .collect();
    View {
        text: out.join("\n"),
        arrows,
        folded: folds.len(),
        blocks,
    }
}

/// The text as the box shows it, alone (the tests' shorthand).
#[cfg(test)]
pub(in crate::mapedit) fn show(text: &str, folded: &BTreeSet<String>) -> String {
    view(text, folded).text
}

/// The whole text back from the shown text as it was typed into: each block's lines in
/// place of its placeholder, in order, the rest as typed; with it, each block's first line
/// in that text. The blocks are the ones the box was made with (`View::blocks`): the typing
/// is never scanned for them, so what it did to the lines around a fold can't swap a block
/// for another or lose one. Refused, naming the span, when a placeholder was changed, split
/// or taken out (its lines can't be told from the typing: unfold it to edit it), or when a
/// line typed reads as a placeholder (it would be read as JSON and fail; so it is said here).
pub(in crate::mapedit) fn unshow(
    shown: &str,
    blocks: &[Block],
) -> Result<(String, Vec<usize>), String> {
    if blocks.is_empty() {
        return Ok((shown.to_string(), vec![]));
    }
    let name = |b: &Block| {
        if b.path.is_empty() {
            "The whole file".to_string()
        } else {
            b.path.clone()
        }
    };
    let typed: Vec<&str> = shown.split('\n').collect();
    let mut out: Vec<&str> = Vec::with_capacity(typed.len());
    let mut starts = Vec::with_capacity(blocks.len());
    let mut at = 0;
    for b in blocks {
        let Some(found) = typed[at..].iter().position(|l| **l == b.placeholder) else {
            return Err(format!(
                "{} is folded and its line was changed or taken out; unfold it to edit it",
                name(b)
            ));
        };
        out.extend_from_slice(&typed[at..at + found]);
        starts.push(out.len());
        out.extend(b.lines.iter().map(String::as_str));
        at += found + 1;
    }
    out.extend_from_slice(&typed[at..]);
    // a placeholder typed over again, somewhere else (two folded rows alike share one
    // placeholder, so it is the lines reading as one against the blocks that have it)
    for b in blocks {
        let alike = blocks
            .iter()
            .filter(|o| o.placeholder == b.placeholder)
            .count();
        let lines = typed.iter().filter(|l| **l == b.placeholder).count();
        if lines > alike {
            return Err(format!(
                "{} is folded and its line is there {} times; unfold it to edit it",
                name(b),
                lines
            ));
        }
    }
    Ok((out.join("\n"), starts))
}

/// The folds keyed again after a read-back: each folded path of the text before (`before`,
/// its spans) becomes the path of the span that now starts where its lines went. A block's
/// lines move as one, so a fold inside a block keeps its place from the block's start; a
/// fold the typing left no span for is dropped.
pub(in crate::mapedit) fn rekey(
    folded: &BTreeSet<String>,
    before: &[Span],
    blocks: &[Block],
    starts: &[usize],
    text: &str,
) -> BTreeSet<String> {
    let now = spans(text);
    let mut out = BTreeSet::new();
    for s in before.iter().filter(|s| folded.contains(&s.path)) {
        let Some(k) = blocks
            .iter()
            .position(|b| b.at <= s.lines.0 && s.lines.1 < b.at + b.lines.len())
        else {
            continue;
        };
        let line = starts[k] + (s.lines.0 - blocks[k].at);
        if let Some(n) = now.iter().find(|n| n.lines.0 == line) {
            out.insert(n.path.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{Chunk, CHUNK};

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    /// The test editor's record (a map of rows): the whole object, then its multi-line
    /// lists, each with its path and what it holds.
    #[test]
    fn the_spans_of_a_record() {
        let ed = crate::mapedit::jumps::tests::editor();
        let text = content::to_text(&ed.map.records().0);
        let spans = spans(&text);
        assert_eq!(spans[0].path, "", "the whole file first");
        assert!(spans[0].object);
        assert_eq!(spans[0].lines.0, 0);
        assert_eq!(spans[0].lines.1, text.lines().count() - 1);
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(spans[0].count, value.as_object().unwrap().len());
        let paths: Vec<&str> = spans.iter().map(|s| s.path.as_str()).collect();
        assert!(
            paths.contains(&"terrain") && paths.contains(&"levels"),
            "{paths:?}"
        );
        assert!(paths.contains(&"buildings"), "{paths:?}");
        // every span's count is the value's, and its lines open and close it
        let lines: Vec<&str> = text.split('\n').collect();
        for s in &spans {
            let v = value.pointer(&to_pointer(&s.path)).expect(&s.path);
            let n = v
                .as_object()
                .map(|o| o.len())
                .or(v.as_array().map(|a| a.len()));
            assert_eq!(Some(s.count), n, "{}", s.path);
            assert_eq!(v.is_object(), s.object, "{}", s.path);
            let open = lines[s.lines.0].trim_end();
            assert!(
                open.ends_with(if s.object { '{' } else { '[' }),
                "{}: {open}",
                s.path
            );
            let close = lines[s.lines.1].trim();
            assert!(
                close.starts_with(if s.object { '}' } else { ']' }),
                "{}: {close}",
                s.path
            );
        }
        // a building's own object (its floors are objects, so it can't go on one line)
        assert!(paths.contains(&"buildings[0]"), "{paths:?}");
    }

    /// `props[2].at` as a JSON pointer, `/props/2/at`.
    fn to_pointer(path: &str) -> String {
        let mut out = String::new();
        for part in path.split('.').filter(|p| !p.is_empty()) {
            let (key, rest) = part.split_once('[').unwrap_or((part, ""));
            if !key.is_empty() {
                out.push('/');
                out.push_str(key);
            }
            for idx in rest.split(']').filter(|i| !i.is_empty()) {
                out.push('/');
                out.push_str(idx.trim_start_matches('['));
            }
        }
        out
    }

    /// A chunk square: the whole object, `terrain` and `levels` (one number per line, so
    /// each row spans lines too), each row `terrain[i]` with as many items as the square is
    /// wide.
    #[test]
    fn the_spans_of_a_square() {
        let ed = crate::mapedit::json::tests::chunked();
        let c: Chunk = serde_json::from_str(&ed.json.text).unwrap();
        let text = content::to_text(&c);
        let spans = spans(&text);
        let find = |p: &str| {
            spans
                .iter()
                .find(|s| s.path == p)
                .unwrap_or_else(|| panic!("{p}"))
        };
        assert_eq!(find("").count, 4, "map, chunk, terrain, levels");
        assert_eq!(find("terrain").count, 6, "6 rows");
        assert_eq!(find("levels").count, 6);
        assert_eq!(find("terrain[3]").count, CHUNK as usize);
        assert!(!find("terrain[3]").object && find("terrain[3]").comma);
        assert!(!find("terrain[5]").comma, "the last row has no comma");
        assert_eq!(spans.len(), 1 + 2 + 12);
        assert_eq!(
            find("terrain[3]").placeholder(),
            format!("    [ … {CHUNK} items ],")
        );
        assert_eq!(
            find("terrain").placeholder(),
            "  \"terrain\": [ … 6 items ],"
        );
        assert_eq!(find("").placeholder(), "{ … 4 fields }");
    }

    /// Folded, the text is shorter and reads back as it was; a fold inside another folded
    /// span is swallowed by it; nothing folded, or nothing that spans lines, is the text.
    #[test]
    fn show_and_unshow_round_trip() {
        let ed = crate::mapedit::json::tests::chunked();
        let text = ed.json.text.clone();
        let all = text.lines().count();
        assert_eq!(show(&text, &BTreeSet::new()), text);
        let rows = set(&["terrain[0]", "terrain[1]", "levels[2]"]);
        let shown = show(&text, &rows);
        assert_eq!(shown.lines().count(), all - 3 * (CHUNK as usize + 1));
        assert!(shown.contains("\n    [ … 64 items ],\n"), "{shown}");
        assert_eq!(back(&shown, &text, &rows).unwrap(), text);
        // the outer fold swallows the rows inside it
        let nested = set(&["terrain", "terrain[1]", "levels[2]"]);
        let shown = show(&text, &nested);
        assert!(
            shown.contains("\n  \"terrain\": [ … 6 items ],\n"),
            "{shown}"
        );
        // (a row is CHUNK + 2 lines, terrain's list 6 rows and its own 2; each fold is 1)
        assert_eq!(
            shown.lines().count(),
            all - (6 * (CHUNK as usize + 2) + 1) - (CHUNK as usize + 1)
        );
        assert_eq!(back(&shown, &text, &nested).unwrap(), text);
        // the whole file
        let whole = set(&["", "terrain"]);
        assert_eq!(show(&text, &whole), "{ … 4 fields }\n");
        assert_eq!(back("{ … 4 fields }\n", &text, &whole).unwrap(), text);
        // a path that isn't there is nothing
        assert_eq!(show(&text, &set(&["zones"])), text);
        // the arrows: one per span shown, on its shown line, folded or not; the rows inside
        // the folded terrain have none
        let v = view(&text, &nested);
        assert_eq!(v.folded, 2, "terrain and levels[2]; terrain[1] swallowed");
        assert_eq!(
            v.arrows.len(),
            1 + 2 + 6,
            "the file, two lists, the levels rows"
        );
        let shown: Vec<&str> = v.text.split('\n').collect();
        for a in &v.arrows {
            let l = shown[a.line];
            assert_eq!(a.folded, l.contains('…'), "{a:?}: {l}");
            assert!(l.ends_with(['{', '[']) || a.folded, "{a:?}: {l}");
        }
        assert_eq!(
            (
                v.arrows[1].path.as_str(),
                v.arrows[1].line,
                v.arrows[1].folded
            ),
            ("terrain", 3, true)
        );
        assert_eq!(v.arrows[2].path, "levels");
        assert_eq!(v.arrows[3].path, "levels[0]");
        let v = view(&text, &BTreeSet::new());
        assert_eq!((v.folded, v.arrows.len()), (0, 15));
        assert_eq!(v.text, text);
        // a file with no multi-line span
        let flat = "{ \"id\": \"x\", \"at\": [1, 2] }\n";
        assert!(spans(flat).is_empty());
        assert_eq!(show(flat, &set(&[""])), flat);
        assert_eq!(back(flat, flat, &set(&[""])).unwrap(), flat);
    }

    /// Typing outside the folded spans comes through, with the folded lines as they were,
    /// also when lines were added or taken out above a placeholder.
    #[test]
    fn an_edit_outside_a_fold_comes_through() {
        let ed = crate::mapedit::json::tests::chunked();
        let text = ed.json.text.clone();
        let folds = set(&["terrain", "levels[1]"]);
        let shown = show(&text, &folds);
        // a cell of an unfolded row raised, a field changed above, a blank line added
        let typed = shown
            .replace("{\n  \"map\": \"field\"", "{\n\n  \"map\": \"meadow\"")
            .replacen(
                "      0,\n      0,\n      0,",
                "      7,\n      0,\n      0,",
                1,
            );
        assert_ne!(typed, shown);
        let whole = back(&typed, &text, &folds).unwrap();
        let c: Chunk = serde_json::from_str(&whole).expect("JSON again");
        assert_eq!(c.map, "meadow");
        assert_eq!(c.levels[0][0], 7, "the typing kept");
        assert_eq!(
            c.levels[1],
            serde_json::from_str::<Chunk>(&text).unwrap().levels[1]
        );
        assert_eq!(
            c.terrain,
            serde_json::from_str::<Chunk>(&text).unwrap().terrain,
            "the folded part as it was"
        );
        assert!(
            whole.starts_with("{\n\n  \"map\""),
            "the blank line kept: {whole}"
        );
    }

    /// Five props alike, the third folded, the first's lines deleted in the box: the folded
    /// one comes back where its line is, nothing lost or doubled, and the fold is keyed to
    /// its new place.
    #[test]
    fn a_block_keeps_its_place_when_lines_above_go() {
        let props: Vec<serde_json::Value> = (0..5)
            .map(|i| serde_json::json!({ "prop": format!("p{i}"), "fx": { "b": { "c": i } } }))
            .collect();
        let text = content::to_text(&serde_json::json!({ "id": "x", "props": props }));
        assert!(
            text.contains("\n    {\n      \"prop\": \"p0\",\n"),
            "{text}"
        );
        let folds = set(&["props[2]"]);
        let v = view(&text, &folds);
        assert_eq!(v.blocks.len(), 1);
        assert_eq!(v.blocks[0].placeholder, "    { … 2 fields },");
        // p0's eight lines taken out
        let p0 = "    {\n      \"prop\": \"p0\",\n      \"fx\": {\n        \"b\": {\n          \"c\": 0\n        }\n      }\n    },\n";
        assert!(v.text.contains(p0), "{}", v.text);
        let typed = v.text.replacen(p0, "", 1);
        let (whole, starts) = unshow(&typed, &v.blocks).unwrap();
        let got: serde_json::Value = serde_json::from_str(&whole).unwrap();
        let names: Vec<&str> = got["props"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["prop"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["p1", "p2", "p3", "p4"]);
        assert_eq!(got["props"][1], props[2], "the folded one whole");
        let keyed = rekey(&folds, &spans(&text), &v.blocks, &starts, &whole);
        assert_eq!(keyed, set(&["props[1]"]));
        assert_eq!(view(&whole, &keyed).text, typed, "the box as typed");
    }

    /// With `terrain` folded, `"chunk": [0, 0],` typed through `"chunk": [` (an opener for
    /// a moment): the rows come back whole, the fold follows the span to its new path, and
    /// the line finished puts it back.
    #[test]
    fn a_block_survives_an_opener_typed_above() {
        let ed = crate::mapedit::json::tests::chunked();
        let text = ed.json.text.clone();
        let folds = set(&["terrain"]);
        let v = view(&text, &folds);
        let typed = v.text.replacen("\"chunk\": [0, 0],", "\"chunk\": [", 1);
        assert_ne!(typed, v.text);
        let (whole, starts) = unshow(&typed, &v.blocks).unwrap();
        assert_eq!(
            whole.lines().count(),
            text.lines().count(),
            "every row back: {whole}"
        );
        assert!(
            whole.contains("\"chunk\": [\n  \"terrain\": [\n    [\n      0,\n"),
            "{whole}"
        );
        let keyed = rekey(&folds, &spans(&text), &v.blocks, &starts, &whole);
        assert_eq!(
            keyed,
            set(&["chunk.terrain"]),
            "the span under the open chunk"
        );
        let v2 = view(&whole, &keyed);
        assert_eq!(v2.text, typed, "the box as typed");
        // the line finished
        let typed2 = v2.text.replacen("\"chunk\": [", "\"chunk\": [0, 0],", 1);
        let (whole2, starts2) = unshow(&typed2, &v2.blocks).unwrap();
        assert_eq!(whole2, text, "the whole text as it was");
        let keyed2 = rekey(&keyed, &spans(&whole), &v2.blocks, &starts2, &whole2);
        assert_eq!(keyed2, set(&["terrain"]));
        // a fold inside a block keeps its place too
        let both = set(&["terrain", "terrain[3]"]);
        let v3 = view(&text, &both);
        let typed3 = v3.text.replacen("{\n", "{\n\n", 1);
        let (whole3, starts3) = unshow(&typed3, &v3.blocks).unwrap();
        let keyed3 = rekey(&both, &spans(&text), &v3.blocks, &starts3, &whole3);
        assert_eq!(keyed3, both);
    }

    /// A last field with a one-character value (`"seed": 3`) is not an opener: the spans of
    /// such a record match its value, and so do those of the committed maps that have one.
    #[test]
    fn a_one_character_last_field_is_no_opener() {
        let value = serde_json::json!({
            "id": "x",
            "tree_areas": [
                { "cells": [[1, 2], [3, 4]], "model": { "a": { "b": 1 } }, "seed": 3 },
                { "cells": [[1, 2]], "model": { "a": { "b": 2 } }, "seed": 5 }
            ],
            "v": 1
        });
        let text = content::to_text(&value);
        assert!(text.contains("\"seed\": 3\n"), "{text}");
        assert!(text.ends_with("\"v\": 1\n}\n"), "{text}");
        check_against(&text, &value);
        let paths: Vec<String> = spans(&text).into_iter().map(|s| s.path).collect();
        assert_eq!(
            paths,
            [
                "",
                "tree_areas",
                "tree_areas[0]",
                "tree_areas[0].cells",
                "tree_areas[0].model",
                "tree_areas[0].model.a",
                "tree_areas[1]",
                "tree_areas[1].cells",
                "tree_areas[1].model",
                "tree_areas[1].model.a"
            ]
        );
        for map in ["east_field", "block_house", "module_kit", "recipe_roofs"] {
            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../content/data/maps/{map}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            check_against(&text, &value);
            let paths: Vec<String> = spans(&text).into_iter().map(|s| s.path).collect();
            assert!(
                !paths.iter().any(|p| p.ends_with(".seed")),
                "{map}: {paths:?}"
            );
            if map == "east_field" {
                assert!(paths.iter().any(|p| p == "props"), "{paths:?}");
                assert!(!paths.iter().any(|p| p == "tree_areas.props"), "{paths:?}");
            }
        }
    }

    /// Every span of the text is an object or array of the value with as many values, its
    /// first line opening it and its last closing it; the whole file is the first.
    fn check_against(text: &str, value: &serde_json::Value) {
        let spans = spans(text);
        assert_eq!(
            spans[0].path,
            "",
            "the whole file first: {:?}",
            spans.first()
        );
        assert_eq!(spans[0].lines, (0, text.lines().count() - 1));
        let lines: Vec<&str> = text.split('\n').collect();
        for s in &spans {
            let v = value.pointer(&to_pointer(&s.path)).expect(&s.path);
            let n = v
                .as_object()
                .map(|o| o.len())
                .or(v.as_array().map(|a| a.len()));
            assert_eq!(Some(s.count), n, "{}", s.path);
            assert_eq!(v.is_object(), s.object, "{}", s.path);
            let open = lines[s.lines.0].trim_end();
            assert!(
                open.ends_with(if s.object { '{' } else { '[' }),
                "{}: {open}",
                s.path
            );
            let close = lines[s.lines.1].trim();
            assert!(
                close.starts_with(if s.object { '}' } else { ']' }),
                "{}: {close}",
                s.path
            );
        }
    }

    /// The tests' shorthand: the box read back from a text folded at `folded`.
    fn back(shown: &str, text: &str, folded: &BTreeSet<String>) -> Result<String, String> {
        unshow(shown, &view(text, folded).blocks).map(|(t, _)| t)
    }

    /// A placeholder changed, split, taken out, or typed again elsewhere: refused, naming
    /// the span.
    #[test]
    fn an_edited_placeholder_is_refused() {
        let ed = crate::mapedit::json::tests::chunked();
        let text = ed.json.text.clone();
        let folds = set(&["terrain[2]", "levels"]);
        let shown = show(&text, &folds);
        let row = "    [ … 64 items ],";
        let all = "  \"levels\": [ … 6 items ]";
        assert!(shown.contains(row) && shown.contains(all), "{shown}");
        let refused = |typed: String| back(&typed, &text, &folds).unwrap_err();
        let e = refused(shown.replacen(row, "    [ … 63 items ],", 1));
        assert!(e.starts_with("terrain[2] is folded"), "{e}");
        assert!(e.ends_with("unfold it to edit it"), "{e}");
        let e = refused(shown.replacen(row, "    [ …\n 64 items ],", 1));
        assert!(e.starts_with("terrain[2] is folded"), "{e}");
        let e = refused(shown.replacen(&format!("{row}\n"), "", 1));
        assert!(e.starts_with("terrain[2] is folded"), "{e}");
        let e = refused(shown.replacen(all, "  \"levels\": [ … 6 items ], \"x\": 1", 1));
        assert!(e.starts_with("levels is folded"), "{e}");
        let e = refused(shown.replacen(all, &format!("{all}\n{all}"), 1));
        assert!(
            e.contains("levels is folded and its line is there 2 times"),
            "{e}"
        );
        // two rows alike share a placeholder: both folded, both lines there, no complaint
        let both = set(&["terrain[2]", "terrain[3]"]);
        let shown = show(&text, &both);
        assert_eq!(shown.matches(row).count(), 2);
        assert_eq!(back(&shown, &text, &both).unwrap(), text);
        let e = back(&format!("{row}\n{shown}"), &text, &both).unwrap_err();
        assert!(e.contains("is there 3 times"), "{e}");
        // the whole file folded and its one line changed
        let whole = set(&[""]);
        let e = back("{ … 5 fields }\n", &text, &whole).unwrap_err();
        assert!(e.starts_with("The whole file is folded"), "{e}");
    }
}
