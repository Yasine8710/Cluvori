//! Double-tap detection (spec 4.4; issue #4). Fed with key and mouse events by the hook, it says
//! when the chosen modifier was tapped twice: pressed and released twice, each press short, the
//! second press soon after the first release, and nothing else pressed in between. So Ctrl+C then
//! Ctrl+V, Ctrl+click, holding Ctrl, or slow taps never open the bar.

/// The longest press that still counts as a tap, and the longest gap between the two taps.
pub const WINDOW_MS: u64 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mod {
    Ctrl,
    Shift,
    Alt,
}

impl Mod {
    /// From the settings value (`double-ctrl`, ...).
    pub fn from_setting(s: &str) -> Option<Mod> {
        match s {
            crate::settings::DOUBLE_CTRL => Some(Mod::Ctrl),
            crate::settings::DOUBLE_SHIFT => Some(Mod::Shift),
            crate::settings::DOUBLE_ALT => Some(Mod::Alt),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A modifier went down or up (left or right side alike).
    Mod(Mod, bool),
    /// Any other key or a mouse button went down.
    Other,
}

#[derive(Debug, Default)]
pub struct Detector {
    /// When the watched key went down, if it is down now.
    down_at: Option<u64>,
    /// When the first clean tap ended.
    first_up: Option<u64>,
    /// Something else happened while the key was down.
    spoiled: bool,
}

impl Detector {
    pub const fn new() -> Self {
        Self {
            down_at: None,
            first_up: None,
            spoiled: false,
        }
    }

    /// Feeds one event at time `t` (ms). True when this event completes a double tap.
    pub fn feed(&mut self, want: Mod, input: Input, t: u64) -> bool {
        match input {
            Input::Other => {
                self.first_up = None;
                if self.down_at.is_some() {
                    self.spoiled = true;
                }
                false
            }
            Input::Mod(m, _) if m != want => {
                self.reset();
                false
            }
            Input::Mod(_, true) => {
                // Auto-repeat sends more downs while the key is held: keep the first.
                if self.down_at.is_none() {
                    self.down_at = Some(t);
                    self.spoiled = false;
                    if self
                        .first_up
                        .is_some_and(|u| t.saturating_sub(u) > WINDOW_MS)
                    {
                        self.first_up = None;
                    }
                }
                false
            }
            Input::Mod(_, false) => {
                let Some(down) = self.down_at.take() else {
                    return false;
                };
                let clean = !self.spoiled && t.saturating_sub(down) <= WINDOW_MS;
                if !clean {
                    self.first_up = None;
                    return false;
                }
                if self.first_up.is_some() {
                    self.first_up = None;
                    return true;
                }
                self.first_up = Some(t);
                false
            }
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::{Detector, Input, Mod as M};
    use Input::Other;

    fn run(events: &[(Input, u64)]) -> usize {
        let mut d = Detector::default();
        events
            .iter()
            .filter(|(i, t)| d.feed(M::Ctrl, *i, *t))
            .count()
    }

    const DOWN: Input = Input::Mod(M::Ctrl, true);
    const UP: Input = Input::Mod(M::Ctrl, false);

    #[test]
    fn two_quick_taps_open() {
        assert_eq!(run(&[(DOWN, 0), (UP, 80), (DOWN, 200), (UP, 260)]), 1);
    }

    #[test]
    fn auto_repeat_downs_are_one_press() {
        assert_eq!(
            run(&[
                (DOWN, 0),
                (DOWN, 30),
                (UP, 90),
                (DOWN, 200),
                (DOWN, 230),
                (UP, 280)
            ]),
            1
        );
    }

    #[test]
    fn ctrl_c_then_ctrl_v_does_not_open() {
        let e = [
            (DOWN, 0),
            (Other, 50),
            (UP, 120),
            (DOWN, 250),
            (Other, 300),
            (UP, 380),
        ];
        assert_eq!(run(&e), 0);
    }

    #[test]
    fn ctrl_click_twice_does_not_open() {
        // A mouse button down is `Other` as well.
        let e = [
            (DOWN, 0),
            (Other, 40),
            (UP, 90),
            (DOWN, 150),
            (Other, 180),
            (UP, 230),
        ];
        assert_eq!(run(&e), 0);
    }

    #[test]
    fn slow_taps_do_not_open() {
        assert_eq!(run(&[(DOWN, 0), (UP, 80), (DOWN, 600), (UP, 660)]), 0);
    }

    #[test]
    fn holding_ctrl_does_not_count() {
        assert_eq!(run(&[(DOWN, 0), (UP, 900), (DOWN, 1000), (UP, 1050)]), 0);
    }

    #[test]
    fn a_key_between_the_taps_cancels() {
        assert_eq!(
            run(&[(DOWN, 0), (UP, 80), (Other, 120), (DOWN, 200), (UP, 260)]),
            0
        );
    }

    #[test]
    fn other_modifier_cancels() {
        let shift = Input::Mod(M::Shift, true);
        assert_eq!(
            run(&[(DOWN, 0), (UP, 80), (shift, 100), (DOWN, 200), (UP, 260)]),
            0
        );
    }

    #[test]
    fn three_taps_open_once_and_four_open_twice() {
        let three = [
            (DOWN, 0),
            (UP, 50),
            (DOWN, 100),
            (UP, 150),
            (DOWN, 200),
            (UP, 250),
        ];
        assert_eq!(run(&three), 1);
        let four = [
            (DOWN, 0),
            (UP, 50),
            (DOWN, 100),
            (UP, 150),
            (DOWN, 200),
            (UP, 250),
            (DOWN, 300),
            (UP, 350),
        ];
        assert_eq!(run(&four), 2);
    }
}
