//! Tests of copied settings (`OBJ-12`), on the sample project:
//! cards n1 (strands n2, n5), n7 (n8, n12), n15 (n16, locked), n19 (n20 and spline n22 with
//! strand n23), n25 (n26), n29 (n30). Modifiers: clump n3 n9 n21 n24 n27, frizz n4 n14 n28
//! n31, wave n6 n17 n32, taper n10, bend n11, flyaway n13, cut n18.

use serde_json::{json, Value};

use super::*;
use crate::clipboard::Clipboard;
use crate::commands::{apply, Command, CommandError};
use crate::editor::Editor;
use crate::model::{Material, ModifierKind, Orient, Strand};
use crate::presets::{COLOR_KEYS, SHAPE_KEYS};

const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

fn sample() -> Project {
    Project::from_json_str(SAMPLE).unwrap()
}

fn paste(settings: &Settings, targets: &[NodeRef]) -> Command {
    Command::SettingsPaste {
        settings: settings.clone(),
        targets: targets.to_vec(),
        materials: Vec::new(),
    }
}

fn message(error: CommandError) -> String {
    error.to_string()
}

/// The JSON form of a strand without the fields that are settings.
fn rest_of_strand(strand: &Strand) -> Value {
    let mut value = serde_json::to_value(strand).unwrap();
    let map = value.as_object_mut().unwrap();
    for key in STRAND_SETTINGS {
        map.remove(key);
    }
    value
}

#[test]
fn strand_settings_are_shape_and_colour_of_the_presets() {
    // Both ways of giving the colour are settings (`COL-7`).
    let keys: Vec<&str> = SHAPE_KEYS
        .iter()
        .chain(&COLOR_KEYS)
        .chain(&crate::model::PIGMENT_KEYS)
        .copied()
        .collect();
    assert_eq!(STRAND_SETTINGS.to_vec(), keys);
    // Every key is a field of a strand, and none of them places or names it.
    let strand = Strand::default().to_full_value();
    for key in STRAND_SETTINGS {
        assert!(strand.get(key).is_some(), "{key}");
    }
    for key in [
        "id", "name", "visible", "open", "lock", "pos", "spread", "offV", "length", "rot", "ampK",
        "mods",
    ] {
        assert!(!STRAND_SETTINGS.contains(&key), "{key}");
    }
}

#[test]
fn copy_takes_the_settings_of_each_kind() {
    let p = sample();
    let strand = Settings::copy(&p, &NodeRef::strand("n5")).unwrap();
    assert_eq!(strand.kind(), SettingsKind::Strand);
    assert_eq!(strand.values().len(), STRAND_SETTINGS.len());
    assert_eq!(strand.values()["count"], json!(36));
    assert_eq!(strand.values()["colTip"], json!("#e2c08c"));

    let card = Settings::copy(&p, &NodeRef::card("n1")).unwrap();
    assert_eq!(
        Value::Object(card.values().clone()),
        json!({"w": 0.25, "h": 1.5, "rot": -90.0, "mirror": false})
    );

    let spline = Settings::copy(&p, &NodeRef::spline("n22")).unwrap();
    assert_eq!(spline.kind(), SettingsKind::Spline);
    assert_eq!(spline.values()["pts"].as_array().unwrap().len(), 3);

    let wave = Settings::copy(&p, &NodeRef::modifier("n6")).unwrap();
    assert_eq!(wave.kind(), SettingsKind::Modifier(ModifierType::Wave));
    assert_eq!(
        Value::Object(wave.values().clone()),
        json!({"amp": 0.025, "freq": 2.2, "phase": 0.0, "phaseRand": 1.0, "ampRand": 0.5,
            "freqRand": 0.0, "pos": 0.5, "range": 2.0, "per": 0.0,
            // The mask goes with the settings of a modifier.
            "maskLeft": 0.0, "maskRight": 1.0, "curveLeft": 1.0, "curveRight": 1.0,
            "curvePts": []})
    );

    let material = Settings::copy_material(&p, "ID_01").unwrap();
    assert_eq!(
        Value::Object(material.values().clone()),
        json!({"ratio": 2.0, "orient": "h"})
    );
    assert_eq!(Settings::copy_material(&p, "m1"), Some(material));

    // Nothing to copy: an entry that is not there, a strand id asked as a card.
    assert_eq!(Settings::copy(&p, &NodeRef::strand("nope")), None);
    assert_eq!(Settings::copy(&p, &NodeRef::card("n2")), None);
    assert_eq!(Settings::copy_material(&p, "nope"), None);
}

#[test]
fn strand_to_strand_keeps_name_place_and_modifiers() {
    let mut p = sample();
    let source = p.strand("n5").unwrap().clone();
    let before = p.strand("n8").unwrap().clone();
    let settings = Settings::copy(&p, &NodeRef::strand("n5")).unwrap();
    let outcome = apply(&mut p, &paste(&settings, &[NodeRef::strand("n8")])).unwrap();
    assert!(outcome.skipped.is_empty() && outcome.created.is_empty());
    assert_eq!(outcome.selection, None, "the selection stays");

    let after = p.strand("n8").unwrap();
    assert_eq!(
        (after.count, after.seed, after.thick_root, after.thick_tip),
        (
            source.count,
            source.seed,
            source.thick_root,
            source.thick_tip
        )
    );
    assert_eq!(
        (after.col_root.as_str(), after.col_tip.as_str(), after.spec),
        (
            source.col_root.as_str(),
            source.col_tip.as_str(),
            source.spec
        )
    );
    // Every setting is the source's, everything else is what the target had.
    let (got, from) = (
        serde_json::to_value(after).unwrap(),
        serde_json::to_value(&source).unwrap(),
    );
    for key in STRAND_SETTINGS {
        assert_eq!(got[key], from[key], "{key}");
    }
    assert_eq!(rest_of_strand(after), rest_of_strand(&before));
    assert_eq!(
        after.mods, before.mods,
        "modifiers are entries of their own"
    );
    assert_eq!(
        (after.id.as_str(), after.name.as_str()),
        ("n8", "Clumps"),
        "id and name stay"
    );
    // The source is untouched.
    assert_eq!(*p.strand("n5").unwrap(), source);
}

/// The thickness curve comes along, and replaces the one of the target.
#[test]
fn the_thickness_curve_is_part_of_the_settings() {
    let mut p = sample();
    let curve = p.strand("n2").unwrap().thick_pts.clone();
    assert_eq!(curve.len(), 1);
    let settings = Settings::copy(&p, &NodeRef::strand("n2")).unwrap();
    apply(&mut p, &paste(&settings, &[NodeRef::strand("n30")])).unwrap();
    assert_eq!(p.strand("n30").unwrap().thick_pts, curve);
    // And back: a strand without points empties the curve.
    let plain = Settings::copy(&p, &NodeRef::strand("n5")).unwrap();
    apply(&mut p, &paste(&plain, &[NodeRef::strand("n30")])).unwrap();
    assert!(p.strand("n30").unwrap().thick_pts.is_empty());
}

/// A strand in a card and a strand on a custom spline exchange settings; the placement,
/// which means something else on a spline, stays on both sides, and so does the lock.
#[test]
fn strand_in_a_card_and_strand_on_a_spline() {
    let mut p = sample();
    // Give both a placement of their own to see that it stays.
    apply(
        &mut p,
        &Command::StrandSet {
            ids: vec!["n23".into()],
            props: json!({"pos": 0.4, "spread": 0.3, "offV": 0.1, "length": 0.8})
                .as_object()
                .unwrap()
                .clone(),
            clamp_to_card: false,
        },
    )
    .unwrap();
    let in_card = p.strand("n16").unwrap().clone();
    let on_spline = p.strand("n23").unwrap().clone();
    assert!(in_card.lock && p.spline_of_strand("n23").is_some());

    // Card → spline.
    let settings = Settings::copy(&p, &NodeRef::strand("n16")).unwrap();
    apply(&mut p, &paste(&settings, &[NodeRef::strand("n23")])).unwrap();
    let after = p.strand("n23").unwrap().clone();
    assert_eq!((after.count, after.seed), (in_card.count, in_card.seed));
    assert_eq!(after.col_tip, in_card.col_tip);
    assert_eq!(
        (
            after.pos,
            after.spread,
            after.off_v,
            after.length,
            after.rot
        ),
        (0.4, 0.3, 0.1, 0.8, 0.0)
    );
    assert!(
        !after.lock,
        "the lock belongs to the place, it is not copied"
    );
    assert_eq!(rest_of_strand(&after), rest_of_strand(&on_spline));
    assert_eq!(p.spline_of_strand("n23").unwrap().id, "n22");

    // Spline → card: the locked strand stays locked and in place.
    let settings = Settings::new(
        SettingsKind::Strand,
        Settings::copy(&p, &NodeRef::strand("n20"))
            .unwrap()
            .values()
            .clone(),
    );
    apply(&mut p, &paste(&settings, &[NodeRef::strand("n23")])).unwrap();
    let from_spline = Settings::copy(&p, &NodeRef::strand("n23")).unwrap();
    apply(&mut p, &paste(&from_spline, &[NodeRef::strand("n16")])).unwrap();
    let after = p.strand("n16").unwrap();
    assert_eq!(after.count, p.strand("n20").unwrap().count);
    assert_eq!(rest_of_strand(after), rest_of_strand(&in_card));
    assert!(after.lock);
}

#[test]
fn modifier_to_modifier_of_the_same_type_only() {
    let mut p = sample();
    let wave = Settings::copy(&p, &NodeRef::modifier("n6")).unwrap();
    let source = p.modifier("n6").unwrap().clone();
    // Hide one target: visibility is not a setting.
    apply(
        &mut p,
        &Command::set_visible(NodeKind::Modifier, &["n17"], false),
    )
    .unwrap();
    let frizz_before = p.modifier("n31").unwrap().clone();

    // Two waves fit, the frizz and the flyaway do not.
    let targets = [
        NodeRef::modifier("n17"),
        NodeRef::modifier("n31"),
        NodeRef::modifier("n32"),
        NodeRef::modifier("n13"),
    ];
    let outcome = apply(&mut p, &paste(&wave, &targets)).unwrap();
    assert_eq!(
        outcome.skipped,
        [NodeRef::modifier("n31"), NodeRef::modifier("n13")]
    );
    for id in ["n17", "n32"] {
        let m = p.modifier(id).unwrap();
        assert_eq!(m.kind, source.kind, "{id}");
        assert_eq!(m.id, id);
    }
    assert!(!p.modifier("n17").unwrap().visible, "still hidden");
    assert_eq!(*p.modifier("n31").unwrap(), frizz_before);

    // Flyaway → flyaway.
    apply(
        &mut p,
        &Command::ModifierAdd {
            strands: vec!["n2".into()],
            kind: "flyaway".into(),
            props: Default::default(),
        },
    )
    .unwrap();
    let added = p.strand("n2").unwrap().mods.last().unwrap().id.clone();
    let flyaway = Settings::copy(&p, &NodeRef::modifier("n13")).unwrap();
    apply(
        &mut p,
        &paste(&flyaway, &[NodeRef::modifier(added.clone())]),
    )
    .unwrap();
    assert_eq!(
        p.modifier(&added).unwrap().params()[..2],
        [("percent", 0.6), ("amp", 0.45)]
    );

    // Never between two types, although frizz and wave share parameter names.
    let before = p.clone();
    let error = apply(&mut p.clone(), &paste(&wave, &[NodeRef::modifier("n31")])).unwrap_err();
    assert_eq!(
        message(error),
        "The settings come from a modifier \"wave\"; the target is not a modifier \"wave\"."
    );
    assert_eq!(p, before);
}

#[test]
fn every_modifier_type_copies_all_its_parameters() {
    for ty in ModifierType::ALL {
        let mut p = sample();
        // Two modifiers of the type on two strands; the first gets values of its own.
        let mut ids = Vec::new();
        for strand in ["n2", "n30"] {
            apply(
                &mut p,
                &Command::ModifierAdd {
                    strands: vec![strand.into()],
                    kind: ty.tag().into(),
                    props: Default::default(),
                },
            )
            .unwrap();
            ids.push(p.strand(strand).unwrap().mods.last().unwrap().id.clone());
        }
        let props: Props = ty
            .params()
            .iter()
            .enumerate()
            .map(|(i, info)| {
                (
                    info.key.to_owned(),
                    json!(info.min + (info.max - info.min) * (0.1 + 0.1 * i as f64)),
                )
            })
            .collect();
        apply(
            &mut p,
            &Command::ModifierSet {
                ids: vec![ids[0].clone()],
                props,
            },
        )
        .unwrap();
        let settings = Settings::copy(&p, &NodeRef::modifier(ids[0].clone())).unwrap();
        assert_eq!(
            settings.values().len(),
            ty.params().len() + ty.curves().len(),
            "{}",
            ty.tag()
        );
        apply(
            &mut p,
            &paste(&settings, &[NodeRef::modifier(ids[1].clone())]),
        )
        .unwrap();
        assert_eq!(
            p.modifier(&ids[1]).unwrap().kind,
            p.modifier(&ids[0]).unwrap().kind,
            "{}",
            ty.tag()
        );
        assert_ne!(
            p.modifier(&ids[1]).unwrap().kind,
            ModifierKind::new(*ty),
            "{}",
            ty.tag()
        );
    }
}

#[test]
fn a_modifier_of_an_unknown_type_has_no_settings() {
    let mut p = sample();
    p.strand_mut("n2")
        .unwrap()
        .mods
        .push(serde_json::from_value(json!({"id": "x1", "type": "braid", "twist": 3})).unwrap());
    assert_eq!(Settings::copy(&p, &NodeRef::modifier("x1")), None);
    assert_eq!(
        SettingsKind::of_node(&p, &NodeRef::modifier("x1")),
        None,
        "nothing fits it either"
    );
    let wave = Settings::copy(&p, &NodeRef::modifier("n6")).unwrap();
    assert!(!wave.fits(&p, &NodeRef::modifier("x1")));
}

#[test]
fn card_to_card_keeps_the_position_and_the_locked_strands() {
    let mut p = sample();
    // n19 is 0.25 × 0.6 at 0°; n15 (0.25 × 1.5 at −90°) holds the locked strand n16.
    let before = p.card("n15").unwrap().clone();
    let corners_before = crate::geom::strand_box_corners_doc(
        &before,
        &crate::geom::strand_box(&before, &before.strands[0]),
    );
    apply(&mut p, &Command::card_set(&["n19"], "mirror", true)).unwrap();
    let settings = Settings::copy(&p, &NodeRef::card("n19")).unwrap();
    apply(&mut p, &paste(&settings, &[NodeRef::card("n15")])).unwrap();
    let after = p.card("n15").unwrap();
    assert_eq!(
        (after.w, after.h, after.rot, after.mirror),
        (0.25, 0.6, 0.0, true)
    );
    assert_eq!((after.cx, after.cy), (before.cx, before.cy), "not moved");
    assert_eq!(
        (after.name.as_str(), after.visible, after.strands.len()),
        (before.name.as_str(), before.visible, 1)
    );
    // The locked strand keeps its size: its box is as long as it was.
    let corners_after = crate::geom::strand_box_corners_doc(
        after,
        &crate::geom::strand_box(after, &after.strands[0]),
    );
    let length = |c: &[crate::geom::Vec2; 4]| {
        ((c[3][0] - c[0][0]).powi(2) + (c[3][1] - c[0][1]).powi(2)).sqrt()
    };
    assert!((length(&corners_after) - length(&corners_before)).abs() < 1e-9);
}

#[test]
fn spline_to_spline_takes_the_curve() {
    let mut p = sample();
    apply(
        &mut p,
        &Command::SplineAdd {
            card: "n25".into(),
            name: Some("Other".into()),
            pts: None,
        },
    )
    .unwrap();
    let other = p.card("n25").unwrap().splines[0].id.clone();
    let curve = p.spline("n22").unwrap().pts.clone();
    assert_ne!(p.spline(&other).unwrap().pts, curve);
    let settings = Settings::copy(&p, &NodeRef::spline("n22")).unwrap();
    apply(&mut p, &paste(&settings, &[NodeRef::spline(other.clone())])).unwrap();
    let spline = p.spline(&other).unwrap();
    assert_eq!(spline.pts, curve);
    assert_eq!(spline.name, "Other");
    assert!(
        spline.strands.is_empty(),
        "the strands on it are not copied"
    );
    assert_eq!(p.spline("n22").unwrap().strands.len(), 1);

    // A curve needs two points, also when the settings come from outside.
    let broken = Settings::new(
        SettingsKind::Spline,
        json!({"pts": [{"u": 0.5, "v": 0.1}]})
            .as_object()
            .unwrap()
            .clone(),
    );
    assert!(apply(&mut p.clone(), &paste(&broken, &[NodeRef::spline(other)])).is_err());
}

#[test]
fn material_id_to_material_id_takes_the_layout() {
    let mut p = sample();
    apply(
        &mut p,
        &Command::MaterialAdd {
            name: Some("Fringe".into()),
            ratio: Some(4.0),
            orient: Some(Orient::Vertical),
            index: None,
        },
    )
    .unwrap();
    let settings = Settings::copy_material(&p, "Fringe").unwrap();
    let outcome = apply(
        &mut p,
        &Command::SettingsPaste {
            settings: settings.clone(),
            targets: vec![NodeRef::card("n1")],
            materials: vec!["ID_01".into(), "m1".into()],
        },
    )
    .unwrap();
    assert_eq!(outcome.skipped, [NodeRef::card("n1")]);
    let first: &Material = p.first_material();
    assert_eq!((first.ratio, first.orient), (4.0, Orient::Vertical));
    assert_eq!((first.name.as_str(), first.cards.len()), ("ID_01", 6));

    // Other settings do not go to a material ID, and a material ID's go nowhere else.
    let strand = Settings::copy(&p, &NodeRef::strand("n2")).unwrap();
    let error = apply(
        &mut p.clone(),
        &Command::SettingsPaste {
            settings: strand,
            targets: vec![NodeRef::strand("n5")],
            materials: vec!["m1".into()],
        },
    )
    .unwrap_err();
    assert_eq!(
        message(error),
        "The settings come from a strand and cannot be pasted to a material ID."
    );
    let error = apply(&mut p.clone(), &paste(&settings, &[NodeRef::card("n1")])).unwrap_err();
    assert_eq!(
        message(error),
        "The settings come from a material ID; the target is not a material ID."
    );
    assert!(matches!(
        apply(
            &mut p.clone(),
            &Command::SettingsPaste {
                settings,
                targets: vec![],
                materials: vec!["nope".into()],
            },
        ),
        Err(CommandError::NoMaterial(_))
    ));
}

#[test]
fn the_wrong_kind_changes_nothing_and_says_why() {
    let p = sample();
    let strand = Settings::copy(&p, &NodeRef::strand("n2")).unwrap();
    for (targets, text) in [
        (
            vec![NodeRef::modifier("n6")],
            "The settings come from a strand; the target is not a strand.",
        ),
        (
            vec![NodeRef::card("n1"), NodeRef::spline("n22")],
            "The settings come from a strand; none of the 2 targets is a strand.",
        ),
        (
            vec![],
            "The settings come from a strand; name the entries to paste them to.",
        ),
    ] {
        let mut copy = p.clone();
        let error = apply(&mut copy, &paste(&strand, &targets)).unwrap_err();
        assert_eq!(message(error), text);
    }
    // A target that does not exist is an error of its own.
    assert!(matches!(
        apply(&mut p.clone(), &paste(&strand, &[NodeRef::strand("nope")])),
        Err(CommandError::NotFound { .. })
    ));
    // Settings may not smuggle in fields that are none: the name, the place.
    for key in ["name", "pos", "lock", "visible", "mods"] {
        let mut values = strand.values().clone();
        values.insert(key.to_owned(), json!(1));
        let forged = Settings::new(SettingsKind::Strand, values);
        let error = apply(&mut p.clone(), &paste(&forged, &[NodeRef::strand("n5")])).unwrap_err();
        assert!(
            message(error)
                .starts_with(&format!("The settings of a strand have no field \"{key}\"")),
            "{key}"
        );
    }
    // A broken colour is caught like in `strand_set`.
    let mut values = strand.values().clone();
    values.insert("colRoot".to_owned(), json!("brown"));
    let forged = Settings::new(SettingsKind::Strand, values);
    assert!(apply(&mut p.clone(), &paste(&forged, &[NodeRef::strand("n5")])).is_err());
}

#[test]
fn a_mixed_selection_changes_the_fitting_entries() {
    let mut p = sample();
    let settings = Settings::copy(&p, &NodeRef::strand("n5")).unwrap();
    let card_before = p.card("n7").unwrap().clone();
    let targets = [
        NodeRef::strand("n2"),
        NodeRef::card("n7"),
        NodeRef::strand("n23"),
        NodeRef::strand("n2"),
        NodeRef::modifier("n3"),
    ];
    let outcome = apply(&mut p, &paste(&settings, &targets)).unwrap();
    assert_eq!(
        outcome.skipped,
        [NodeRef::card("n7"), NodeRef::modifier("n3")],
        "each skipped entry once"
    );
    assert_eq!(p.strand("n2").unwrap().count, 36);
    assert_eq!(p.strand("n23").unwrap().count, 36);
    assert_eq!(
        *p.card("n7").unwrap(),
        card_before,
        "the card is not touched"
    );
    // Pasting onto the source itself changes nothing.
    let rest = p.clone();
    apply(&mut p, &paste(&settings, &[NodeRef::strand("n5")])).unwrap();
    assert_eq!(p, rest);
}

#[test]
fn pasting_is_one_undo_step_and_copying_none() {
    let mut e = Editor::new(sample());
    let start = e.project().clone();
    let settings = Settings::copy(e.project(), &NodeRef::strand("n5")).unwrap();
    assert_eq!((e.undo_len(), e.is_modified()), (0, false));

    let targets: Vec<NodeRef> = ["n2", "n8", "n12", "n23"]
        .into_iter()
        .map(NodeRef::strand)
        .collect();
    e.apply(&paste(&settings, &targets)).unwrap();
    assert_eq!(e.undo_len(), 1);
    assert!(targets
        .iter()
        .all(|t| e.project().strand(&t.id).unwrap().count == 36));
    assert!(e.undo());
    assert_eq!(*e.project(), start);
    assert!(e.redo());
    assert_eq!(e.project().strand("n12").unwrap().count, 36);

    // A paste that fits nothing leaves neither a change nor a step.
    let (revision, steps) = (e.revision(), e.undo_len());
    assert!(e
        .apply(&paste(&settings, &[NodeRef::modifier("n3")]))
        .is_err());
    assert_eq!((e.revision(), e.undo_len()), (revision, steps));
    // Neither does one that brings what is already there.
    e.apply(&paste(&settings, &targets)).unwrap();
    assert_eq!((e.revision(), e.undo_len()), (revision, steps));
}

#[test]
fn settings_and_whole_entries_are_two_stores() {
    let p = sample();
    let settings = Settings::copy(&p, &NodeRef::strand("n5")).unwrap();
    let entries = Clipboard::copy(&p, NodeKind::Strand, &["n5".to_owned()]).unwrap();
    // Neither reads the JSON of the other, so one text clipboard can carry either without
    // the two being mixed up.
    let (a, b) = (settings.to_json_string(), entries.to_json_string());
    assert!(
        a.starts_with(r##"{"of":"strand","values":{"colRoot":"#5a3a1e","##),
        "{a}"
    );
    assert_eq!(Settings::from_json_str(&a), Some(settings.clone()));
    assert_eq!(Settings::from_json_str(&b), None);
    assert_eq!(Clipboard::from_json_str(&a), None);
    assert_eq!(Settings::from_json_str("some other text"), None);

    let wave = Settings::copy(&p, &NodeRef::modifier("n6")).unwrap();
    let text = wave.to_json_string();
    assert!(
        text.starts_with(r#"{"of":"modifier","type":"wave","values":{"amp":0.025,"#),
        "{text}"
    );
    assert_eq!(Settings::from_json_str(&text), Some(wave));
    for broken in [
        r#"{"of":"modifier","values":{}}"#,
        r#"{"of":"modifier","type":"braid","values":{}}"#,
        r#"{"of":"strand","type":"wave","values":{}}"#,
        r#"{"of":"hat","values":{}}"#,
    ] {
        assert_eq!(Settings::from_json_str(broken), None, "{broken}");
    }

    // The command carries them as JSON, like every command.
    let cmd = paste(&settings, &[NodeRef::strand("n2")]);
    let json = serde_json::to_value(&cmd).unwrap();
    assert_eq!(json["cmd"], "settings_paste");
    assert_eq!(json["settings"]["of"], "strand");
    assert!(json.get("materials").is_none());
    assert_eq!(serde_json::from_value::<Command>(json).unwrap(), cmd);
    let short: Command = serde_json::from_value(json!({
        "cmd": "settings_paste",
        "settings": {"of": "strand", "values": {"count": 12}},
        "targets": [{"kind": "strand", "id": "n2"}],
    }))
    .unwrap();
    let mut p = p;
    apply(&mut p, &short).unwrap();
    let strand = p.strand("n2").unwrap();
    assert_eq!(
        (strand.count, strand.seed),
        (12, 3),
        "a part of the settings"
    );
}

/// Settings go from one project to another: they hold values, no ids.
#[test]
fn settings_carry_over_to_another_project() {
    let source = sample();
    let settings = Settings::copy(&source, &NodeRef::strand("n5")).unwrap();
    let wave = Settings::copy(&source, &NodeRef::modifier("n6")).unwrap();
    let mut other = Project::new_empty();
    let card = apply(
        &mut other,
        &Command::CardAdd {
            name: None,
            frame: None,
            with_strand: true,
            material: None,
        },
    )
    .unwrap()
    .created[0]
        .id
        .clone();
    let strand = other.card(&card).unwrap().strands[0].id.clone();
    apply(
        &mut other,
        &paste(&settings, &[NodeRef::strand(strand.clone())]),
    )
    .unwrap();
    assert_eq!(other.strand(&strand).unwrap().col_tip, "#e2c08c");
    apply(
        &mut other,
        &Command::ModifierAdd {
            strands: vec![strand.clone()],
            kind: "wave".into(),
            props: Default::default(),
        },
    )
    .unwrap();
    let modifier = other.strand(&strand).unwrap().mods[0].id.clone();
    apply(
        &mut other,
        &paste(&wave, &[NodeRef::modifier(modifier.clone())]),
    )
    .unwrap();
    assert_eq!(
        other.modifier(&modifier).unwrap().kind.get("freq"),
        Some(2.2)
    );
}

#[test]
fn clump_settings_carry_position_mask_and_curve() {
    // Clumps n3 (strand n2) and n9 (strand n8).
    let mut editor = Editor::new(sample());
    let mut props = Props::new();
    for (key, value) in [
        ("centerRand", json!(0.25)),
        ("translateX", json!(-0.75)),
        ("maskLeft", json!(0.1)),
        ("maskRight", json!(0.8)),
        ("curveLeft", json!(0.9)),
        ("curveRight", json!(0.1)),
        (
            "curvePts",
            json!([{"t": 0.3, "v": 0.7}, {"t": 0.6, "v": 0.2}]),
        ),
    ] {
        props.insert(key.into(), value);
    }
    editor
        .apply(&Command::ModifierSet {
            ids: vec!["n3".into()],
            props: props.clone(),
        })
        .unwrap();
    let settings = Settings::copy(editor.project(), &NodeRef::modifier("n3")).unwrap();
    for (key, value) in &props {
        assert_eq!(settings.values().get(key), Some(value), "{key}");
    }
    // Through the text of the clipboard and back.
    let settings = Settings::from_json_str(&settings.to_json_string()).unwrap();

    let before = editor.project().modifier("n9").unwrap().clone();
    editor
        .apply(&paste(&settings, &[NodeRef::modifier("n9")]))
        .unwrap();
    let (source, target) = (
        editor.project().modifier("n3").unwrap(),
        editor.project().modifier("n9").unwrap(),
    );
    assert_eq!(target.kind, source.kind);
    assert_eq!(target.kind.curve("curvePts").unwrap().len(), 2);
    assert_eq!((target.id.as_str(), target.visible), ("n9", before.visible));
    // One undo step takes all of it back, the curve included.
    assert!(editor.undo());
    assert_eq!(*editor.project().modifier("n9").unwrap(), before);

    // Settings written by hand may hold only the curve.
    let mut only_curve = Props::new();
    only_curve.insert("curvePts".into(), json!([{"t": 0.5, "v": 0.5}]));
    let settings = Settings::new(SettingsKind::Modifier(ModifierType::Clump), only_curve);
    editor
        .apply(&paste(&settings, &[NodeRef::modifier("n9")]))
        .unwrap();
    let target = editor.project().modifier("n9").unwrap();
    assert_eq!(target.kind.curve("curvePts").unwrap().len(), 1);
    assert_eq!(target.kind.get("strength"), before.kind.get("strength"));
    // The settings of a clump do not go onto a wave.
    assert!(editor
        .apply(&paste(&settings, &[NodeRef::modifier("n6")]))
        .is_err());
}

/// `COL-7`: settings carry the way the colour is given and the values of both ways, also
/// those the project file leaves out because they have their starting values.
#[test]
fn strand_settings_carry_the_pigment() {
    let mut p = sample();
    apply(
        &mut p,
        &Command::StrandSet {
            ids: vec!["n2".into()],
            props:
                json!({"colorMode": "melanin", "melanin": 0.6, "redness": 0.8, "dye": "#ffe0c0"})
                    .as_object()
                    .unwrap()
                    .clone(),
            clamp_to_card: false,
        },
    )
    .unwrap();
    let source = p.strand("n2").unwrap().clone();
    let settings = Settings::copy(&p, &NodeRef::strand("n2")).unwrap();
    assert_eq!(settings.values().len(), STRAND_SETTINGS.len());
    assert_eq!(settings.values()["colorMode"], "melanin");
    assert_eq!(settings.values()["melanin"], 0.6);
    // At their starting values, and so not in the project file, but copied all the same.
    assert_eq!(settings.values()["tintRoot"], "#ffffff");
    assert_eq!(settings.values()["melaninVar"], 0.2);
    // Through text, as the system clipboard carries them.
    let settings = Settings::from_json_str(&settings.to_json_string()).unwrap();

    // The target had other pigment values and its own colours.
    apply(
        &mut p,
        &Command::StrandSet {
            ids: vec!["n8".into()],
            props: json!({"melaninVar": 0.9, "tintRoot": "#000000", "melanin": 0.1})
                .as_object()
                .unwrap()
                .clone(),
            clamp_to_card: false,
        },
    )
    .unwrap();
    let before = p.strand("n8").unwrap().clone();
    assert_eq!(before.color_mode, crate::model::ColorMode::Colors);
    apply(&mut p, &paste(&settings, &[NodeRef::strand("n8")])).unwrap();
    let after = p.strand("n8").unwrap();
    assert_eq!(after.color_mode, crate::model::ColorMode::Melanin);
    assert_eq!((after.melanin, after.redness), (0.6, 0.8));
    assert_eq!(after.dye, "#ffe0c0");
    assert_eq!(
        (after.melanin_var, after.tint_root.as_str()),
        (0.2, "#ffffff"),
        "the starting values of the source replace what the target had"
    );
    assert_eq!(
        (&after.col_root, &after.col_tip),
        (&source.col_root, &source.col_tip),
        "the colours of the other way come along"
    );
    assert_eq!(
        crate::color::StrandColor::from_strand(after),
        crate::color::StrandColor::from_strand(&source),
        "the target shows the colour of the source"
    );
    assert_eq!(rest_of_strand(after), rest_of_strand(&before));

    // Settings must not bring a value the commands refuse.
    let mut values = settings.values().clone();
    values.insert("melanin".into(), json!(2));
    let wrong = Settings::new(SettingsKind::Strand, values);
    // (On a copy: a command that fails leaves its target half done, the editor rolls back.)
    let error = apply(&mut p.clone(), &paste(&wrong, &[NodeRef::strand("n8")])).unwrap_err();
    assert!(message(error).contains("\"melanin\" must be between 0 and 1"));
    // Settings copied by a version without the pigment (18 fields) still paste: the target
    // keeps its way and its pigment.
    let mut old = settings.values().clone();
    for key in crate::model::PIGMENT_KEYS {
        old.remove(key);
    }
    old.insert("spec".into(), json!(0.33));
    apply(
        &mut p,
        &paste(
            &Settings::new(SettingsKind::Strand, old),
            &[NodeRef::strand("n8")],
        ),
    )
    .unwrap();
    let after = p.strand("n8").unwrap();
    assert_eq!(
        (after.color_mode, after.melanin, after.spec),
        (crate::model::ColorMode::Melanin, 0.6, 0.33)
    );
}
