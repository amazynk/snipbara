//! When a mouse button went down and came up again.
use std::time::Duration;

/// The main button and the other one.
type Pair<T> = [T; 2];

/// A press that came before the first look can be counted this much later.
const LATE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Down {
        other: bool,
    },
    Up,
    /// Down and up again before anyone looked.
    Tap {
        other: bool,
    },
}

/// macOS counts presses up to 0.3 seconds late, and two quick ones at once. So
/// the state of a button says when it went down. The count only finds a tap
/// that was over between two looks.
pub struct Buttons {
    down: Pair<bool>,
    seen: Pair<u32>,
}

impl Buttons {
    pub fn new(down: Pair<bool>, counted: Pair<u32>) -> Self {
        let seen = counted;
        Self { down, seen }
    }

    /// `since` is the time since the first look.
    pub fn look(&mut self, down: Pair<bool>, counted: Pair<u32>, since: Duration) -> Vec<Event> {
        let mut events = vec![];
        for i in 0..2 {
            let other = i == 1;
            if self.down[i] != down[i] {
                events.push(if down[i] {
                    self.seen[i] = self.seen[i].wrapping_add(1);
                    Event::Down { other }
                } else {
                    Event::Up
                });
            }
            let missed = counted[i].wrapping_sub(self.seen[i]).cast_signed();
            if missed > 0 {
                self.seen[i] = counted[i];
                if since > LATE {
                    events.push(Event::Tap { other });
                }
            }
        }
        self.down = down;
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As macOS 27.3 reported them on an M3 Max.
    #[test]
    fn a_double_click_is_two_presses_although_the_count_comes_late() {
        let mut buttons = Buttons::new([false; 2], [35, 0]);
        let mut look = |ms, down, counted| {
            let since = Duration::from_millis(ms);
            buttons.look([down, false], [counted, 0], since)
        };
        // The click that started the recording is counted only now.
        assert_eq!(look(40, false, 36), []);
        let (press, tap) = (Event::Down { other: false }, Event::Tap { other: false });
        assert_eq!(look(1376, true, 36), [press]);
        assert_eq!(look(1431, false, 36), [Event::Up]);
        assert_eq!(look(1493, true, 36), [press]);
        assert_eq!(look(1548, false, 36), [Event::Up]);
        assert_eq!(look(1793, false, 38), []);
        // One that was too quick to see.
        assert_eq!(look(2400, false, 39), [tap]);
        assert_eq!(look(2408, false, 39), []);
    }
}
