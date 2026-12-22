//! Names of copies (`OBJ-13`): a copy carries **one** copy marker, however often it is copied.
//!
//! Duplicating or pasting an entry used to append `_copy` (cards, material IDs) or ` copy`
//! (strands, custom splines) each time, so a card that was copied again and again ended up
//! as `Card_01_copy_copy_copy`. The rule now:
//!
//! - A name without a marker gets the marker of its kind: `Card_01` → `Card_01_copy`.
//! - A name that already ends in a marker keeps it and gets no second one:
//!   `Card_01_copy` → `Card_01_copy`.
//! - A name with several markers (from a project of an older version) is shortened to one,
//!   the last one: `Card_01_copy_copy_copy` → `Card_01_copy`. Only the copy gets the short
//!   name; nothing is renamed when a project is loaded.
//! - Material IDs must stay unique, because their name is part of the file names of the
//!   export: the first copy is `Hair_copy`, the next ones `Hair_copy2`, `Hair_copy3`, …
//!   A copy of `Hair_copy2` is again a copy of `Hair` and takes the next free number.
//!
//! Both spellings of the marker are recognised on every kind of entry, so a strand the user
//! named `Fringe_copy` stays `Fringe_copy` and does not become `Fringe_copy copy`.

/// Marker of copied cards and material IDs.
pub const MARKER_UNDERSCORE: &str = "_copy";
/// Marker of copied strands and custom splines.
pub const MARKER_SPACE: &str = " copy";

const MARKERS: [&str; 2] = [MARKER_UNDERSCORE, MARKER_SPACE];

fn strip_marker(name: &str) -> Option<(&str, &'static str)> {
    MARKERS
        .into_iter()
        .find_map(|marker| name.strip_suffix(marker).map(|rest| (rest, marker)))
}

/// A number behind a marker, as material IDs carry it: `Hair_copy2`, and `Hair_copy_2` as
/// versions before this rule wrote it. Returns the name up to and including the marker.
fn strip_number(name: &str) -> Option<&str> {
    let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if digits.len() == name.len() {
        return None;
    }
    let before = digits.strip_suffix('_').unwrap_or(digits);
    strip_marker(before).map(|_| before)
}

/// Splits a name into what stands in front of its copy markers and the last marker it ends
/// in (`None` if it ends in none). With `numbered` a number behind a marker belongs to the
/// marker (`Hair_copy2` → `Hair`).
pub fn split_copy_name(name: &str, numbered: bool) -> (&str, Option<&'static str>) {
    let mut base = name;
    let mut last = None;
    loop {
        let rest = if numbered {
            strip_number(base).unwrap_or(base)
        } else {
            base
        };
        match strip_marker(rest) {
            Some((shorter, marker)) => {
                last.get_or_insert(marker);
                base = shorter;
            }
            None => break,
        }
    }
    (base, last)
}

/// The name of a copy of a card, strand or custom spline called `name`: with exactly one
/// copy marker at its end. `marker` is the one of the kind ([`MARKER_UNDERSCORE`] or
/// [`MARKER_SPACE`]); a name that already ends in a marker keeps that one.
pub fn copy_name(name: &str, marker: &str) -> String {
    let (base, found) = split_copy_name(name, false);
    format!("{base}{}", found.unwrap_or(marker))
}

/// The name of a copy of the material ID called `name` that no other material ID has yet:
/// `Hair_copy`, then `Hair_copy2`, `Hair_copy3`, … `taken` says whether a name is in use.
pub fn material_copy_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (base, found) = split_copy_name(name, true);
    let marker = found.unwrap_or(MARKER_UNDERSCORE);
    let first = format!("{base}{marker}");
    if !taken(&first) {
        return first;
    }
    let mut n = 2u32;
    loop {
        let numbered = format!("{first}{n}");
        if !taken(&numbered) {
            return numbered;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::Clipboard;
    use crate::commands::{apply, Command};
    use crate::model::{NodeKind, Project};

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    fn sample() -> Project {
        Project::from_json_str(SAMPLE).unwrap()
    }

    #[test]
    fn a_copy_gets_one_marker_and_keeps_the_one_it_has() {
        assert_eq!(copy_name("Card_01", MARKER_UNDERSCORE), "Card_01_copy");
        assert_eq!(copy_name("Card_01_copy", MARKER_UNDERSCORE), "Card_01_copy");
        assert_eq!(copy_name("Swoosh", MARKER_SPACE), "Swoosh copy");
        assert_eq!(copy_name("Swoosh copy", MARKER_SPACE), "Swoosh copy");
        // The spelling the name already has wins over the one of the kind.
        assert_eq!(copy_name("Fringe_copy", MARKER_SPACE), "Fringe_copy");
        assert_eq!(copy_name("Card copy", MARKER_UNDERSCORE), "Card copy");
        // Names of older projects are shortened to one marker, the last one.
        assert_eq!(
            copy_name("Card_01_copy_copy_copy_copy_copy_copy_copy_copy", "_copy"),
            "Card_01_copy"
        );
        assert_eq!(copy_name("A_copy copy", MARKER_UNDERSCORE), "A copy");
        // Only a marker at the end counts, and only in this spelling.
        assert_eq!(copy_name("copy_of_A", MARKER_UNDERSCORE), "copy_of_A_copy");
        assert_eq!(copy_name("A_copy_B", MARKER_UNDERSCORE), "A_copy_B_copy");
        assert_eq!(copy_name("Photocopy", MARKER_UNDERSCORE), "Photocopy_copy");
        assert_eq!(copy_name("A_Copy", MARKER_UNDERSCORE), "A_Copy_copy");
        // A number behind a marker is part of the name of a card.
        assert_eq!(copy_name("A_copy2", MARKER_UNDERSCORE), "A_copy2_copy");
        // Nothing but a marker, and nothing at all.
        assert_eq!(copy_name("_copy", MARKER_UNDERSCORE), "_copy");
        assert_eq!(copy_name("", MARKER_UNDERSCORE), "_copy");
        assert_eq!(copy_name("Größe 髪", MARKER_SPACE), "Größe 髪 copy");
    }

    #[test]
    fn split_names_the_base_and_the_last_marker() {
        assert_eq!(split_copy_name("A", false), ("A", None));
        assert_eq!(split_copy_name("A_copy", false), ("A", Some("_copy")));
        assert_eq!(split_copy_name("A copy_copy", false), ("A", Some("_copy")));
        assert_eq!(split_copy_name("A_copy2", false), ("A_copy2", None));
        assert_eq!(split_copy_name("A_copy2", true), ("A", Some("_copy")));
        assert_eq!(split_copy_name("A_copy_2", true), ("A", Some("_copy")));
        assert_eq!(split_copy_name("A_copy_copy_3", true), ("A", Some("_copy")));
        // A number that follows no marker is part of the name.
        assert_eq!(split_copy_name("ID_01", true), ("ID_01", None));
        assert_eq!(
            split_copy_name("ID_01_copy", true),
            ("ID_01", Some("_copy"))
        );
    }

    #[test]
    fn copies_of_a_material_id_are_numbered() {
        let names = ["Hair", "Hair_copy", "Hair_copy2"];
        let taken = |name: &str| names.contains(&name);
        assert_eq!(material_copy_name("Hair", taken), "Hair_copy3");
        // A copy of a copy is a copy of the original.
        assert_eq!(material_copy_name("Hair_copy", taken), "Hair_copy3");
        assert_eq!(material_copy_name("Hair_copy2", taken), "Hair_copy3");
        assert_eq!(material_copy_name("Other", taken), "Other_copy");
        // The numbering of versions before the rule (`_copy_2`) is understood.
        assert_eq!(material_copy_name("Hair_copy_2", taken), "Hair_copy3");
        assert_eq!(material_copy_name("Hair_copy_copy", taken), "Hair_copy3");
        assert_eq!(material_copy_name("ID_01", |_| false), "ID_01_copy");
    }

    fn card_names(p: &Project) -> Vec<String> {
        p.cards().map(|c| c.name.clone()).collect()
    }

    /// A case from use: copy a card, paste it, copy the copy, paste it, and so on.
    #[test]
    fn pasting_a_card_again_and_again_adds_one_marker() {
        let mut p = sample();
        let first = p.materials[0].cards[0].clone();
        let mut source = first.id.clone();
        for _ in 0..4 {
            let clipboard =
                Clipboard::copy(&p, NodeKind::Card, std::slice::from_ref(&source)).unwrap();
            let out = apply(
                &mut p,
                &Command::Paste {
                    clipboard,
                    targets: Vec::new(),
                    material: None,
                    moved: false,
                },
            )
            .unwrap();
            source = out.created[0].id.clone();
            assert_eq!(
                p.card(&source).unwrap().name,
                format!("{}_copy", first.name)
            );
        }
        let copies = card_names(&p)
            .iter()
            .filter(|name| name.ends_with("_copy"))
            .count();
        assert_eq!(copies, 4);
        assert!(card_names(&p)
            .iter()
            .all(|name| !name.contains("_copy_copy")));
    }

    #[test]
    fn duplicating_keeps_to_one_marker_for_every_kind() {
        let mut p = sample();
        let duplicate = |p: &mut Project, kind: NodeKind, id: &str| -> String {
            apply(p, &Command::duplicate(kind, &[id])).unwrap().created[0]
                .id
                .clone()
        };
        // Card.
        let card = p.materials[0].cards[0].clone();
        let copy = duplicate(&mut p, NodeKind::Card, &card.id);
        let again = duplicate(&mut p, NodeKind::Card, &copy);
        assert_eq!(p.card(&copy).unwrap().name, format!("{}_copy", card.name));
        assert_eq!(p.card(&again).unwrap().name, format!("{}_copy", card.name));
        // Strand ("n2" is "Base Dense").
        let copy = duplicate(&mut p, NodeKind::Strand, "n2");
        let again = duplicate(&mut p, NodeKind::Strand, &copy);
        assert_eq!(p.strand(&copy).unwrap().name, "Base Dense copy");
        assert_eq!(p.strand(&again).unwrap().name, "Base Dense copy");
        // Custom spline ("n22").
        let name = p.spline("n22").unwrap().name.clone();
        let copy = duplicate(&mut p, NodeKind::Spline, "n22");
        let again = duplicate(&mut p, NodeKind::Spline, &copy);
        assert_eq!(p.spline(&copy).unwrap().name, format!("{name} copy"));
        assert_eq!(p.spline(&again).unwrap().name, format!("{name} copy"));
        // Modifiers have no name: nothing to mark.
        let before = p.modifier("n3").unwrap().clone();
        let copy = duplicate(&mut p, NodeKind::Modifier, "n3");
        assert_eq!(p.modifier(&copy).unwrap().kind, before.kind);
    }

    /// A card with several markers from an older project: loading leaves it alone, its copy
    /// has one marker.
    #[test]
    fn an_old_name_with_several_markers_is_shortened_only_in_the_copy() {
        let mut p = sample();
        let id = p.materials[0].cards[0].id.clone();
        apply(
            &mut p,
            &Command::Rename {
                kind: NodeKind::Card,
                id: id.clone(),
                name: "Card_01_copy_copy_copy".into(),
            },
        )
        .unwrap();
        let reloaded = Project::from_json_str(&p.to_json_string()).unwrap();
        assert_eq!(reloaded.card(&id).unwrap().name, "Card_01_copy_copy_copy");
        let mut p = reloaded;
        let out = apply(&mut p, &Command::duplicate(NodeKind::Card, &[&id])).unwrap();
        assert_eq!(p.card(&id).unwrap().name, "Card_01_copy_copy_copy");
        assert_eq!(p.card(&out.created[0].id).unwrap().name, "Card_01_copy");
    }

    /// Cut and paste is a move: the name stays, and so does the place in the UV space.
    #[test]
    fn a_moved_card_keeps_its_name_and_place() {
        let mut p = sample();
        let card = p.materials[0].cards[0].clone();
        let clipboard =
            Clipboard::copy(&p, NodeKind::Card, std::slice::from_ref(&card.id)).unwrap();
        apply(&mut p, &Command::delete(NodeKind::Card, &[&card.id])).unwrap();
        let out = apply(
            &mut p,
            &Command::Paste {
                clipboard: clipboard.clone(),
                targets: Vec::new(),
                material: None,
                moved: true,
            },
        )
        .unwrap();
        let moved = p.card(&out.created[0].id).unwrap().clone();
        assert_eq!(moved.name, card.name);
        assert_eq!((moved.cx, moved.cy), (card.cx, card.cy));
        // Pasted once more it is a copy: marked and set off.
        let out = apply(
            &mut p,
            &Command::Paste {
                clipboard,
                targets: Vec::new(),
                material: None,
                moved: false,
            },
        )
        .unwrap();
        let copy = p.card(&out.created[0].id).unwrap();
        assert_eq!(copy.name, format!("{}_copy", card.name));
        assert!(copy.cx > card.cx);
        // The command reads without the field, as clients of older versions send it.
        let json = serde_json::json!({
            "cmd": "paste",
            "clipboard": { "kind": "card", "items": [] },
        });
        let command: Command = serde_json::from_value(json).unwrap();
        assert!(matches!(command, Command::Paste { moved: false, .. }));
    }

    /// Material IDs stay unique with at most one marker, whatever is duplicated how often.
    #[test]
    fn duplicated_material_ids_stay_unique() {
        let mut p = sample();
        let first = p.materials[0].id.clone();
        let base = p.materials[0].name.clone();
        let mut last = first.clone();
        let mut made = Vec::new();
        for round in 0..5 {
            // Alternately a copy of the original and a copy of the last copy.
            let source = if round % 2 == 0 { &first } else { &last };
            let out = apply(
                &mut p,
                &Command::MaterialDuplicate {
                    ids: vec![source.clone()],
                },
            )
            .unwrap();
            last = out.materials[0].clone();
            made.push(p.material(&last).unwrap().name.clone());
        }
        assert_eq!(
            made,
            [
                format!("{base}_copy"),
                format!("{base}_copy2"),
                format!("{base}_copy3"),
                format!("{base}_copy4"),
                format!("{base}_copy5"),
            ]
        );
        let mut names: Vec<&str> = p.materials.iter().map(|m| m.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), p.materials.len());
        assert!(names.iter().all(|name| name.matches("copy").count() <= 1));
        // The cards inside keep their names: the material ID is the copy, not its cards.
        let copy = p.material(&last).unwrap();
        assert_eq!(copy.cards[0].name, p.materials[0].cards[0].name);
        // Two at once in one command.
        let ids: Vec<String> = p.materials.iter().take(2).map(|m| m.id.clone()).collect();
        apply(&mut p, &Command::MaterialDuplicate { ids }).unwrap();
        let mut names: Vec<&str> = p.materials.iter().map(|m| m.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), p.materials.len());
    }
}
