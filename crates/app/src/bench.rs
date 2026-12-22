//! `--bench-drag=<seconds>`: measures whether dragging a slider in the UV space stays smooth
//! while the 3D viewport shows hair with live maps.
//!
//! A real drag cannot be scripted from outside, so the program plays one itself: once the
//! scene and the hair maps are there, it selects the first strand and moves its root
//! thickness up and down (a value no card border limits), one change per frame through the same call a slider of the Strand tab
//! uses (`Session::set_prop`, coalesced into one undo step). Every change gives a new
//! revision: the strand texture of the UV work area is rendered again and the live maps
//! start a new cycle, as in a drag by hand. The time between two frames is recorded; at the
//! end the statistics go to the log and the window closes.
//!
//! What the numbers are: the time from one frame of the UI to the next. The frame pacer
//! holds it at the monitor interval as long as a frame costs less; a frame that costs more
//! shows as a longer interval. With `--bench-drag=<seconds>,free` the pacer is off during
//! the run: then the interval is what a frame really costs (UI, strand texture, live maps,
//! 3D picture, presenting without VSync). Work the graphics card finishes later does not
//! show unless it makes presenting wait.

use std::time::Instant;

use fhs_core::NodeKind;

use crate::session::{PropTarget, Session};

/// Rest after everything is loaded before the measurement starts.
const SETTLE_SECONDS: f64 = 1.0;
/// One sweep of the slider there and back.
const SWEEP_SECONDS: f64 = 2.0;
/// The slider that is played: "Root" of the thickness in the Strand tab.
const PLAYED_PARAM: &str = "thickRoot";

enum Phase {
    /// Until scene and maps are there; then since when they are.
    Waiting(Option<f64>),
    Running {
        since: f64,
    },
    Done,
}

pub struct DragBench {
    seconds: f64,
    /// Run without the frame pacer: measures the cost of a frame instead of its pacing.
    pub free: bool,
    phase: Phase,
    last_frame: Option<Instant>,
    intervals_ms: Vec<f32>,
    cycles_at_start: u64,
}

/// Result of a run; times in milliseconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub frames: usize,
    pub seconds: f64,
    pub mean: f32,
    pub median: f32,
    pub p95: f32,
    pub p99: f32,
    pub max: f32,
    /// Frames that took more than one and a half monitor intervals: visible stutter.
    pub late: usize,
    /// How often new hair maps became visible during the run.
    pub map_cycles: u64,
}

impl Report {
    /// Statistics of frame intervals; `target_ms` is the monitor interval.
    pub fn of(intervals_ms: &[f32], seconds: f64, target_ms: f32, map_cycles: u64) -> Self {
        let mut sorted = intervals_ms.to_vec();
        sorted.sort_by(f32::total_cmp);
        let at = |share: f32| -> f32 {
            if sorted.is_empty() {
                return 0.0;
            }
            let index = ((sorted.len() - 1) as f32 * share).round() as usize;
            sorted[index]
        };
        let mean = if sorted.is_empty() {
            0.0
        } else {
            sorted.iter().sum::<f32>() / sorted.len() as f32
        };
        Self {
            frames: sorted.len(),
            seconds,
            mean,
            median: at(0.5),
            p95: at(0.95),
            p99: at(0.99),
            max: at(1.0),
            late: sorted.iter().filter(|ms| **ms > target_ms * 1.5).count(),
            map_cycles,
        }
    }
}

impl DragBench {
    /// `spec` is the value of the switch: seconds, optionally followed by `,free`.
    pub fn parse(spec: &str) -> Option<Self> {
        let (seconds, mode) = spec.split_once(',').unwrap_or((spec, ""));
        let seconds = seconds.trim().parse().ok()?;
        Some(Self::new(seconds, mode.trim().eq_ignore_ascii_case("free")))
    }

    pub fn new(seconds: f64, free: bool) -> Self {
        Self {
            seconds: seconds.clamp(0.5, 120.0),
            free,
            phase: Phase::Waiting(None),
            last_frame: None,
            intervals_ms: Vec::new(),
            cycles_at_start: 0,
        }
    }

    /// While this is true the application renders the 3D viewport as it does while the
    /// window has the focus, and asks for the next frame at once.
    pub fn running(&self) -> bool {
        matches!(self.phase, Phase::Running { .. })
    }

    pub fn finished(&self) -> bool {
        matches!(self.phase, Phase::Done)
    }

    /// Once per frame, before the UI is built. `ready`: nothing is loading any more.
    /// `map_cycles`: completed cycles of the live maps so far. Returns the report in the
    /// frame the run ends.
    pub fn frame(
        &mut self,
        now: f64,
        ready: bool,
        target_ms: f32,
        map_cycles: u64,
        session: &mut Session,
    ) -> Option<Report> {
        match self.phase {
            Phase::Waiting(since) => {
                if !ready {
                    self.phase = Phase::Waiting(None);
                    return None;
                }
                let since = since.unwrap_or(now);
                self.phase = Phase::Waiting(Some(since));
                if now - since >= SETTLE_SECONDS {
                    let strand = session
                        .project()
                        .cards()
                        .flat_map(|card| card.strands.iter())
                        .map(|strand| strand.id.clone())
                        .next();
                    let Some(strand) = strand else {
                        log::warn!("--bench-drag: das Projekt hat keinen Strand");
                        self.phase = Phase::Done;
                        return None;
                    };
                    session.set_sel(Some(NodeKind::Strand), vec![strand], false);
                    self.phase = Phase::Running { since: now };
                    self.last_frame = Some(Instant::now());
                    self.cycles_at_start = map_cycles;
                }
                None
            }
            Phase::Running { since } => {
                let frame = Instant::now();
                if let Some(last) = self.last_frame.replace(frame) {
                    self.intervals_ms
                        .push(frame.duration_since(last).as_secs_f32() * 1000.0);
                }
                let t = now - since;
                if t >= self.seconds {
                    self.phase = Phase::Done;
                    return Some(Report::of(
                        &self.intervals_ms,
                        t,
                        target_ms,
                        map_cycles.saturating_sub(self.cycles_at_start),
                    ));
                }
                session.set_prop(&PropTarget::Strand, PLAYED_PARAM, slider_value(t), true);
                None
            }
            Phase::Done => None,
        }
    }
}

/// Where the played slider stands `t` seconds into the run: around its default, up and
/// down once per sweep, in steps of the slider.
fn slider_value(t: f64) -> f64 {
    let phase = t / SWEEP_SECONDS * std::f64::consts::TAU;
    ((2.2 + 1.5 * phase.sin()) * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::{PresetLibrary, Project};

    #[test]
    fn the_switch_takes_seconds_and_an_optional_mode() {
        let paced = DragBench::parse("10").expect("seconds");
        assert!(!paced.free && paced.seconds == 10.0);
        let free = DragBench::parse(" 5 , FREE").expect("seconds and mode");
        assert!(free.free && free.seconds == 5.0);
        assert!(DragBench::parse("soon").is_none());
        assert_eq!(DragBench::parse("9999").expect("clamped").seconds, 120.0);
    }

    #[test]
    fn the_report_sorts_out_the_slow_frames() {
        let mut intervals = vec![6.9f32; 97];
        intervals.extend([12.0, 20.0, 40.0]);
        let report = Report::of(&intervals, 1.0, 6.94, 7);
        assert_eq!(report.frames, 100);
        assert_eq!(report.median, 6.9);
        assert_eq!(report.max, 40.0);
        assert_eq!(report.p99, 20.0);
        assert_eq!(report.late, 3, "more than one and a half intervals");
        assert_eq!(report.map_cycles, 7);
        assert!((report.mean - 7.413).abs() < 0.01, "{}", report.mean);
        let empty = Report::of(&[], 0.0, 6.94, 0);
        assert_eq!((empty.frames, empty.max, empty.late), (0, 0.0, 0));
    }

    #[test]
    fn the_run_waits_for_the_scene_then_changes_one_strand_as_one_undo_step() {
        let sample = include_str!("../../../samples/LongHair_A.fhs.json");
        let mut session = Session::new(
            Project::from_json_str(sample).expect("sample"),
            PresetLibrary::defaults(),
            None,
        );
        let start = session.project().materials[0].cards[0].strands[0].clone();
        let mut bench = DragBench::new(0.5, false);
        // Not ready: nothing happens, however long.
        for frame in 0..5 {
            assert!(bench
                .frame(f64::from(frame), false, 7.0, 0, &mut session)
                .is_none());
        }
        assert!(!bench.running());
        // Ready: after the rest the run starts.
        assert!(bench.frame(10.0, true, 7.0, 3, &mut session).is_none());
        assert!(!bench.running());
        assert!(bench.frame(11.1, true, 7.0, 3, &mut session).is_none());
        assert!(bench.running());
        assert_eq!(session.prim_strand(), Some(start.id.clone()));

        let revision = session.editor.revision();
        let mut report = None;
        let mut frames = 0;
        let mut now = 11.1;
        while report.is_none() {
            now += 0.01;
            frames += 1;
            report = bench.frame(now, true, 7.0, 3 + frames / 6, &mut session);
            assert!(frames < 1000, "the run never ends");
        }
        let report = report.expect("report");
        assert!(bench.finished() && !bench.running());
        assert_eq!(report.frames as u64, frames);
        assert!(report.map_cycles >= 7, "{}", report.map_cycles);
        // The strand changed in every frame, but as a single undo step.
        assert!(
            session.editor.revision() >= revision + frames - 1,
            "every frame is a new state: {} -> {}",
            revision,
            session.editor.revision()
        );
        assert_ne!(
            session.project().materials[0].cards[0].strands[0].thick_root,
            start.thick_root
        );
        assert_eq!(session.editor.undo_len(), 1);
        // The played slider stays inside the range of the real one.
        for step in 0..400 {
            let value = slider_value(f64::from(step) * 0.01);
            assert!((0.7..=3.7).contains(&value), "{value}");
        }
    }
}
