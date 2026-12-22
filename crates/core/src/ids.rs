//! Ids for new outliner entries.
//!
//! Ids look like those of the mockup (`n1`, `n2`, …) but are allocated deterministically: the
//! same command on the same project always yields the same ids. That keeps tests, headless runs
//! and MCP sessions reproducible. (The modifier id also feeds the random pattern of the
//! modifier, see `generate.rs`.)

use std::collections::HashSet;

use crate::model::{Card, CustomSpline, Modifier, Project, Strand};

/// Hands out ids that are not used in a project.
#[derive(Debug, Clone)]
pub struct IdAlloc {
    used: HashSet<String>,
    next: u64,
}

impl IdAlloc {
    /// Starts after the highest `n<number>` id of the project.
    pub fn for_project(project: &Project) -> Self {
        let mut used = HashSet::new();
        let mut max = 0u64;
        project.for_each_id(|id| {
            if let Some(n) = id.strip_prefix('n').and_then(|d| d.parse::<u64>().ok()) {
                max = max.max(n);
            }
            used.insert(id.to_owned());
        });
        Self {
            used,
            next: max.saturating_add(1),
        }
    }

    pub fn next_id(&mut self) -> String {
        loop {
            let id = format!("n{}", self.next);
            self.next = self.next.saturating_add(1);
            if self.used.insert(id.clone()) {
                return id;
            }
        }
    }

    /// New ids for a modifier (copy, paste, preset).
    pub fn reid_modifier(&mut self, m: &mut Modifier) {
        m.id = self.next_id();
    }

    /// New ids for a strand and its modifiers.
    pub fn reid_strand(&mut self, s: &mut Strand) {
        s.id = self.next_id();
        for m in &mut s.mods {
            self.reid_modifier(m);
        }
    }

    /// New ids for a custom spline and everything below it.
    pub fn reid_spline(&mut self, sp: &mut CustomSpline) {
        sp.id = self.next_id();
        for s in &mut sp.strands {
            self.reid_strand(s);
        }
    }

    /// New ids for a card and everything below it, in outliner order.
    pub fn reid_card(&mut self, c: &mut Card) {
        c.id = self.next_id();
        for s in &mut c.strands {
            self.reid_strand(s);
        }
        for sp in &mut c.splines {
            self.reid_spline(sp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_after_the_highest_number_and_skips_used_ids() {
        let mut p = Project::new_empty();
        p.materials[0].cards.push(Card {
            id: "n7".into(),
            ..Card::default()
        });
        p.materials[0].cards.push(Card {
            id: "custom".into(),
            ..Card::default()
        });
        p.materials[0].cards.push(Card {
            id: "n2".into(),
            ..Card::default()
        });
        let mut a = IdAlloc::for_project(&p);
        assert_eq!(a.next_id(), "n8");
        assert_eq!(a.next_id(), "n9");
        // Deterministic: a second allocator on the same project gives the same ids.
        assert_eq!(IdAlloc::for_project(&p).next_id(), "n8");
    }

    #[test]
    fn reid_touches_the_whole_subtree() {
        let mut card = Card::default();
        let mut strand = Strand::default();
        strand
            .mods
            .push(Modifier::new("", crate::model::ModifierType::Clump));
        card.strands.push(strand.clone());
        card.splines.push(CustomSpline {
            strands: vec![strand],
            ..CustomSpline::default()
        });
        let mut a = IdAlloc::for_project(&Project::new_empty());
        a.reid_card(&mut card);
        assert_eq!(card.id, "n1");
        assert_eq!(card.strands[0].id, "n2");
        assert_eq!(card.strands[0].mods[0].id, "n3");
        assert_eq!(card.splines[0].id, "n4");
        assert_eq!(card.splines[0].strands[0].mods[0].id, "n6");
    }
}
