//! Clipboard for cards, strands, custom splines and modifiers (`OBJ-10`).
//!
//! The clipboard holds copies of whole entries. Pasting is a command
//! ([`crate::commands::Command::Paste`]) that gives the copies new ids. Cut is copy followed
//! by [`crate::commands::Command::Delete`]. The content serialises to JSON, so the application
//! may also put it on the system clipboard.

use serde::{Deserialize, Serialize};

use crate::model::{Card, CustomSpline, Modifier, NodeKind, Project, Strand};

/// Copied entries of one kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "items", rename_all = "snake_case")]
pub enum Clipboard {
    Card(Vec<Card>),
    Strand(Vec<Strand>),
    Spline(Vec<CustomSpline>),
    Modifier(Vec<Modifier>),
}

impl Clipboard {
    /// Copies the entries with the given ids, in that order. Ids that do not exist are
    /// skipped; `None` if nothing is left.
    pub fn copy(project: &Project, kind: NodeKind, ids: &[String]) -> Option<Self> {
        let clip = match kind {
            NodeKind::Card => Clipboard::Card(
                ids.iter()
                    .filter_map(|id| project.card(id).cloned())
                    .collect(),
            ),
            NodeKind::Strand => Clipboard::Strand(
                ids.iter()
                    .filter_map(|id| project.strand(id).cloned())
                    .collect(),
            ),
            NodeKind::Spline => Clipboard::Spline(
                ids.iter()
                    .filter_map(|id| project.spline(id).cloned())
                    .collect(),
            ),
            NodeKind::Modifier => Clipboard::Modifier(
                ids.iter()
                    .filter_map(|id| project.modifier(id).cloned())
                    .collect(),
            ),
        };
        (!clip.is_empty()).then_some(clip)
    }

    pub fn kind(&self) -> NodeKind {
        match self {
            Clipboard::Card(_) => NodeKind::Card,
            Clipboard::Strand(_) => NodeKind::Strand,
            Clipboard::Spline(_) => NodeKind::Spline,
            Clipboard::Modifier(_) => NodeKind::Modifier,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Clipboard::Card(v) => v.len(),
            Clipboard::Strand(v) => v.len(),
            Clipboard::Spline(v) => v.len(),
            Clipboard::Modifier(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Ids of the copied entries (not of what is inside them), as they were when copied.
    pub fn ids(&self) -> Vec<&str> {
        match self {
            Clipboard::Card(v) => v.iter().map(|c| c.id.as_str()).collect(),
            Clipboard::Strand(v) => v.iter().map(|s| s.id.as_str()).collect(),
            Clipboard::Spline(v) => v.iter().map(|s| s.id.as_str()).collect(),
            Clipboard::Modifier(v) => v.iter().map(|m| m.id.as_str()).collect(),
        }
    }

    pub fn to_json_string(&self) -> String {
        serde_json::to_string(self).expect("clipboard content serialises to JSON")
    }

    /// Reads clipboard content; `None` if the text is something else.
    pub fn from_json_str(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    #[test]
    fn copies_entries_in_the_given_order() {
        let p = Project::from_json_str(SAMPLE).unwrap();
        let ids = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();

        let clip = Clipboard::copy(&p, NodeKind::Strand, &ids(&["n23", "n2", "missing"])).unwrap();
        assert_eq!((clip.kind(), clip.len()), (NodeKind::Strand, 2));
        assert_eq!(clip.ids(), ["n23", "n2"]);
        let Clipboard::Strand(items) = &clip else {
            panic!()
        };
        assert_eq!(
            (items[0].name.as_str(), items[1].name.as_str()),
            ("Swoosh", "Base Dense")
        );
        assert_eq!(
            items[1].mods.len(),
            2,
            "a strand is copied with its modifiers"
        );

        let Some(Clipboard::Card(cards)) = Clipboard::copy(&p, NodeKind::Card, &ids(&["n19"]))
        else {
            panic!()
        };
        assert_eq!((cards[0].strands.len(), cards[0].splines.len()), (1, 1));
        assert_eq!(
            Clipboard::copy(&p, NodeKind::Spline, &ids(&["n22"]))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            Clipboard::copy(&p, NodeKind::Modifier, &ids(&["n3", "n11"]))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            Clipboard::copy(&p, NodeKind::Card, &ids(&["n2"])),
            None,
            "n2 is a strand"
        );
        assert_eq!(Clipboard::copy(&p, NodeKind::Card, &[]), None);
    }

    #[test]
    fn json_round_trip() {
        let p = Project::from_json_str(SAMPLE).unwrap();
        let clip = Clipboard::copy(&p, NodeKind::Modifier, &["n6".to_owned()]).unwrap();
        let text = clip.to_json_string();
        assert!(
            text.starts_with(r#"{"kind":"modifier","items":[{"id":"n6","type":"wave""#),
            "{text}"
        );
        assert_eq!(Clipboard::from_json_str(&text), Some(clip));
        assert_eq!(Clipboard::from_json_str("some other text"), None);
    }
}
