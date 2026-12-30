//! Button order and shared backgrounds are independent of their actions.
//! A nonzero label links adjacent visible neighbours on the same rail.
//! Hidden buttons retain their position and never form empty hit surfaces.
use crate::{config::Config, layout::*};
use serde::{Deserialize, Deserializer, Serialize};
use std::time::{Duration, Instant};

pub(crate) fn read_order<'de, D: Deserializer<'de>>(d: D) -> Result<[String; N], D::Error> {
    let list = Vec::<String>::deserialize(d)?;
    if list.len() == FAMILIES
        && IDS[..FAMILIES]
            .iter()
            .all(|id| list.iter().any(|key| key == id))
    {
        let mut order = Vec::with_capacity(N);
        for id in list {
            if id == IDS[CONTROL] {
                order.extend(
                    STANDARD
                        .into_iter()
                        .filter(|&k| family(k) == CONTROL)
                        .map(|k| IDS[k].to_string()),
                );
            } else {
                order.push(id);
            }
        }
        return Ok(order.try_into().unwrap_or_else(|_| default_order()));
    }
    Ok(list
        .try_into()
        .ok()
        .filter(|a: &[String; N]| IDS.iter().all(|id| a.iter().any(|key| key == id)))
        .unwrap_or_else(default_order))
}

pub(crate) fn read_edges<'de, D: Deserializer<'de>>(d: D) -> Result<[bool; N], D::Error> {
    let list = Vec::<bool>::deserialize(d)?;
    Ok(if list.len() == FAMILIES {
        std::array::from_fn(|i| list[family(i)])
    } else {
        list.try_into().unwrap_or([false; N])
    })
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(transparent)]
pub struct Groups([u8; N]);
impl Default for Groups {
    fn default() -> Self {
        Self(std::array::from_fn(|i| u8::from(family(i) == CONTROL)))
    }
}
impl Groups {
    pub(crate) const SEPARATE: Self = Self([0; N]);
    pub(crate) const ONE: Self = Self([1; N]);
    pub(crate) fn linked(self, a: usize, b: usize) -> bool {
        a != b && self.0[a] != 0 && self.0[a] == self.0[b]
    }
    pub(crate) fn detach(&mut self, slot: usize) {
        self.0[slot] = 0;
    }
    fn free(self) -> u8 {
        (1..=N as u8 + 1).find(|n| !self.0.contains(n)).unwrap_or(1)
    }
    pub(crate) fn attach(&mut self, slot: usize, neighbour: usize) {
        if slot == neighbour {
            return;
        }
        if self.0[neighbour] == 0 {
            self.0[neighbour] = self.free();
        }
        self.0[slot] = self.0[neighbour];
    }
    /// Change one visible seam. Preserve the connected runs on either side.
    pub(crate) fn seam(&mut self, right: usize, rail: &[usize]) {
        let Some(k) = rail.iter().position(|&i| i == right).filter(|k| *k != 0) else {
            return;
        };
        let left = rail[k - 1];
        let split = self.linked(left, right);
        let mut start = k;
        if !split {
            start -= 1;
            while start > 0 && self.linked(rail[start - 1], left) {
                start -= 1
            }
        }
        let mut end = k + 1;
        while end < rail.len() && self.linked(right, rail[end]) {
            end += 1
        }
        let label = self.free();
        for &i in &rail[start..end] {
            self.0[i] = label;
        }
    }
}

impl Config {
    pub(crate) fn position_by(&mut self, slot: usize, target: usize, after: bool) {
        if slot == target {
            return;
        }
        let order = self.sequence();
        let Some(src) = order.iter().position(|&i| i == slot) else {
            return;
        };
        let Some(anchor) = order.iter().position(|&i| i == target) else {
            return;
        };
        let dest = anchor + usize::from(after) - usize::from(src < anchor);
        if src < dest {
            self.order[src..=dest].rotate_left(1);
        } else if src > dest {
            self.order[dest..=src].rotate_right(1);
        }
    }
    pub(crate) fn join_by(&mut self, slot: usize, target: usize, after: bool) {
        self.position_by(slot, target, after);
        self.arrangement.top[slot] = self.arrangement.top[target];
        self.arrangement.groups.attach(slot, target);
    }
    pub(crate) fn rail(&self, top: bool, portable: bool) -> impl Iterator<Item = usize> + '_ {
        self.sequence().into_iter().filter(move |&i| {
            self.arrangement.top[i] == top && present(i, self.music, self.islands, portable)
        })
    }
    pub(crate) fn restore_layout(&mut self) {
        self.order = default_order();
        self.arrangement.top.fill(false);
        self.arrangement.groups = Groups::default();
    }
}

pub const DWELL: Duration = Duration::from_millis(380);
#[derive(Clone, Copy, Debug)]
pub struct Join {
    pub target: usize,
    pub since: Instant,
}
impl Join {
    pub fn progress(self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.since).as_secs_f32() / DWELL.as_secs_f32()).min(1.)
    }
}

/// A shared background is painted once when tints agree. With different
/// tints, clip the same shape at exact shared device-pixel boundaries.
/// Each button keeps its own content, input map and popup animation.
impl Config {
    pub(crate) fn paint_strip(
        &self,
        renderer: &crate::graphics::Renderer,
        row: Row,
        drag: Option<usize>,
        hover: Option<usize>,
    ) {
        let groups = self.arrangement.groups;
        let tint = |k| self.panel_colors.sections[family(k)];
        let paint = |run: &[usize]| {
            let Some((&first, &last)) = run.first().zip(run.last()) else {
                return;
            };
            let mut shape = row[first];
            shape.w = row[last].x + row[last].w - shape.x;
            let fill = tint(first);
            if run.len() == 1 {
                renderer.bar_backdrop(row[first], hover == Some(first), self.islands, fill);
            } else if run.iter().all(|&k| tint(k) == fill) {
                // A pointer highlights only its own button. Keeping this
                // material stationary also preserves partial repaints.
                renderer.bar_backdrop(shape, false, self.islands, fill);
            } else {
                for &k in run {
                    renderer.joined_backdrop(row[k], shape, false, self.islands, tint(k));
                }
            }
        };
        let order = self.sequence();
        for top in [true, false] {
            let mut run = [0; N];
            let mut n = 0;
            for k in order {
                let piece = row[k];
                if piece.alpha < 0.005
                    || piece.w < 0.05
                    || self.arrangement.top[k] != top
                    || drag == Some(k)
                {
                    continue;
                }
                if n > 0 {
                    let j = run[n - 1];
                    let prev = row[j];
                    if !groups.linked(j, k)
                        || (piece.x - (prev.x + prev.w)).abs() > 0.02
                        || (piece.bottom - prev.bottom).abs() > 0.02
                        || (piece.h - prev.h).abs() > 0.02
                        || (piece.alpha - prev.alpha).abs() > 0.002
                        || (piece.r - prev.r).abs() > 0.02
                    {
                        paint(&run[..n]);
                        n = 0;
                    }
                }
                run[n] = k;
                n += 1;
            }
            paint(&run[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{shell::Screen, sizing::Sizes};
    #[test]
    fn old_order_and_top_rails_expand_in_place_and_keep_user_options() {
        let o: Config = serde_json::from_str(
            r#"{
            "Order":["date","controls","apps","music"],
            "Arrangement":{"Top":[false,false,true,false],"Centered":false},
            "Sizes":{"Panel":150,"Menus":110,"Spacing":12,"Icon":29,"Gap":10},
            "PanelColors":{"Sections":[null,null,{"Rgb":723728,"Transparency":29},null]},
            "Glass":true,"ClipHistory":false,"ExtraFields":{"Key":"Value"}
        }"#,
        )
        .unwrap();
        assert_eq!(
            o.sequence(),
            [
                DATE, TRAY, CONTROL, SOUND, LANG, POWER, TODAY, ALERTS, APPS, MUSIC
            ]
        );
        assert_eq!(
            o.rail(true, false).collect::<Vec<_>>(),
            [CONTROL, SOUND, LANG]
        );
        assert_eq!(
            o.rail(false, false).collect::<Vec<_>>(),
            [DATE, APPS, MUSIC]
        );
        assert_eq!(o.sizes.panel, 150);
        assert!(o.glass && !o.arrangement.centered && !o.clip_history);
        for id in [CONTROL, SOUND, LANG, TRAY, POWER, TODAY, ALERTS] {
            let paint = o.panel_colors.sections[family(id)].unwrap();
            assert_eq!(paint.rgb, 723728);
            assert_eq!(paint.transparency, 29);
        }
        let saved = serde_json::to_value(&o).unwrap();
        assert_eq!(saved["ExtraFields"]["Key"], "Value");
        let o2: Config = serde_json::from_value(saved).unwrap();
        assert_eq!(o.order, o2.order);
        assert_eq!(o.arrangement, o2.arrangement);
    }
    #[test]
    fn malformed_order_or_edges_do_not_discard_the_rest_of_the_profile() {
        for a in [
            r#"["apps","apps","controls","date"]"#,
            r#"["other"]"#,
            r#"[]"#,
        ] {
            let value =
                format!(r#"{{"Order":{a},"Arrangement":{{"Top":[true]}},"Bottom":15,"Accent":5}}"#);
            let o: Config = serde_json::from_str(&value).unwrap();
            assert_eq!(o.sequence(), STANDARD);
            assert_eq!(o.arrangement.top, [false; N]);
            assert_eq!(o.bottom, 15.);
            assert_eq!(o.accent, 5);
        }
    }
    #[test]
    fn individual_seam_changes_only_the_adjacent_runs() {
        let mut g = Groups::SEPARATE;
        let row = [CONTROL, APPS, LANG, SOUND, DATE];
        g.attach(CONTROL, LANG);
        g.attach(SOUND, LANG);
        g.seam(LANG, &row);
        assert!(!g.linked(CONTROL, APPS));
        assert!(g.linked(APPS, LANG) && g.linked(LANG, SOUND));
        g.seam(LANG, &row);
        assert!(!g.linked(APPS, LANG));
        assert!(g.linked(LANG, SOUND));
        assert!(!g.linked(CONTROL, APPS) && !g.linked(SOUND, DATE));
        let before = g;
        g.seam(CONTROL, &row);
        assert_eq!(g, before);
    }
    #[test]
    fn keyboard_is_a_real_slot_that_can_join_the_clock_or_audio_on_either_edge() {
        let mut o = Config::default();
        o.arrangement.top[DATE] = true;
        o.join_by(LANG, DATE, false);
        assert_eq!(o.rail(true, false).collect::<Vec<_>>(), [LANG, DATE]);
        o.join_by(LANG, SOUND, true);
        assert_eq!(
            o.rail(false, false).collect::<Vec<_>>(),
            [APPS, MUSIC, CONTROL, SOUND, LANG]
        );
        o.arrangement.groups.detach(LANG);
        assert!(!o.arrangement.groups.linked(SOUND, LANG));
        assert!(o.arrangement.groups.linked(CONTROL, SOUND));
        let mut seq = o.sequence();
        seq.sort();
        assert_eq!(seq, std::array::from_fn(|i| i));
    }
    #[test]
    fn every_pair_can_be_reordered_in_both_directions_without_losing_hidden_buttons() {
        for i in 0..N {
            for j in 0..N {
                for after in [true, false] {
                    let mut o = Config::default();
                    o.position_by(i, j, after);
                    let seq = o.sequence();
                    let a = seq.iter().position(|&id| id == i).unwrap();
                    let b = seq.iter().position(|&id| id == j).unwrap();
                    if i != j {
                        if after {
                            assert_eq!(a, b + 1)
                        } else {
                            assert_eq!(a + 1, b)
                        }
                    } else {
                        assert_eq!(seq, STANDARD);
                    }
                    assert!(
                        seq.into_iter()
                            .filter(|&k| k != i)
                            .eq(STANDARD.into_iter().filter(|&k| k != i))
                    );
                }
            }
        }
    }
    #[test]
    fn no_phantom_work_area_and_no_seams_at_all_rail_combinations() {
        for (dpi, w, h) in [
            (1., 1920, 1080),
            (1.25, 1440, 900),
            (1.5, 1280, 720),
            (3., 3840, 2160),
        ] {
            let s = Screen {
                width: w,
                height: h,
                dpi,
                reserved: 48.,
                ..Default::default()
            };
            for (music, islands, portable) in [
                (false, true, false),
                (true, true, true),
                (true, false, false),
            ] {
                let mut o = Config::default();
                o.music = music;
                o.islands = islands;
                for flags in 0..(1 << N) {
                    o.arrangement.top = std::array::from_fn(|i| flags & (1 << i) != 0);
                    let mut widths = [790., 254., 40., 118., 40., 44., 72., 40., 40., 40.];
                    for (i, w) in widths.iter_mut().enumerate() {
                        if !present(i, music, islands, portable) {
                            *w = 0.
                        }
                    }
                    let g = Geometry {
                        left: false,
                        screen: s.logical(),
                        widths,
                        bottom: 4.,
                        islands,
                        sizes: Sizes {
                            panel: 150,
                            gap: 10,
                            ..Default::default()
                        },
                        flat: false,
                        order: STANDARD,
                        top: o.arrangement.top,
                        groups: Groups::ONE,
                        music,
                        active: None,
                        reserve: 48.,
                    };
                    let row = g.row().map(|p| p.aligned(dpi));
                    assert_eq!(
                        o.arrangement.edges(music, islands, portable),
                        (g.depth(s, false, true) > 0, g.work_depth(s, false) > 0)
                    );
                    for top in [true, false] {
                        let mut end: Option<f32> = None;
                        for k in o.rail(top, portable) {
                            let p = row[k];
                            assert!(
                                p.alpha > 0.5
                                    && p.w > 0.
                                    && p.x >= 0.
                                    && p.x + p.w <= s.logical().0 + 0.001
                            );
                            if let Some(edge) = end {
                                assert!((edge - p.x).abs() < 0.005, "gap on {k} at {dpi}x");
                            }
                            end = Some(p.x + p.w);
                        }
                    }
                }
            }
        }
    }
}
