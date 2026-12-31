//! What someone draws on the screen while a recording runs. The recording never
//! sees it. It becomes marks of the edit instead, so all of it can still be
//! changed or removed afterwards.
use std::time::{Duration, Instant};

/// A stroke stays this long after it was finished, and then goes this fast.
pub const STAYS: Duration = Duration::from_millis(2600);
pub const FADES: f64 = 0.3;

/// Something drawn from one press to its release.
pub struct Stroke {
    /// Parts of the width and the height, from the top left.
    pub points: Vec<(f64, f64)>,
    pub from: Instant,
    pub until: Instant,
}
