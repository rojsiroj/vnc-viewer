//! Decides how much to send at a time, from how quickly the page answers.
//!
//! The page answers every picture once it has arrived. That shows how fast the connection is and how
//! far away the phone is. The aim is to use the whole connection without ever letting a queue build
//! up, because a typed key would have to wait behind it.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

/// How long one picture may keep the connection busy.
const TURN: Duration = Duration::from_millis(30);
/// How much more than needed to keep the connection busy may be under way.
const SPARE: Duration = Duration::from_millis(15);
/// How long a change of the whole screen should take, if a lower quality can achieve that.
const WHOLE_CHANGE: Duration = Duration::from_millis(50);
/// Now and then the connection must fall quiet, or its real delay can't be seen.
const QUIET_EVERY: Duration = Duration::from_secs(3);
const MOST_PICTURES: usize = 16;
/// Every JPEG starts with about 600 bytes of tables, so very small pictures are wasteful.
const FEWEST_PIXELS: usize = 12 * 64 * 64;
/// Sharp ones have more bytes for each pixel.
const FEWEST_SHARP_PIXELS: usize = 2 * 64 * 64;
/// Smaller pictures say little about the speed.
const TELLING: usize = 3_000;

/// Limits for the speed, in bytes per second.
const SLOWEST: f64 = 2e4;
const FASTEST: f64 = 2e7;

const LOWEST: u8 = 20;
pub const GOOD: u8 = 75;
pub const SHARP: u8 = 85;

pub struct Pace {
    /// In bytes per second.
    speed: f64,
    /// How long the last few answers took when nothing else was under way.
    delays: [Option<Duration>; 3],
    /// Pictures that weren't answered yet: when each was sent, its size, and whether it was alone.
    under_way: VecDeque<(Instant, usize, bool)>,
    /// When the last answered picture was sent, and when it was answered.
    last_answer: Option<(Instant, Instant)>,
    quiet_at: Option<Instant>,
    /// Bytes per pixel at `GOOD` quality. It depends on what the screen shows.
    detail: f64,
    /// The slowest answer since the last report.
    slowest: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            speed: 4e5,
            delays: [None; 3],
            under_way: VecDeque::new(),
            last_answer: None,
            quiet_at: None,
            detail: 0.15,
            slowest: Duration::ZERO,
        }
    }
}

/// How the size of a picture grows with its quality, compared with `GOOD`.
fn weight(quality: u8) -> f64 {
    // Sharp pictures also keep every pixel's color.
    if quality >= SHARP { 2.0 } else { f64::from(quality) / f64::from(GOOD) }
}

impl Pace {
    pub fn sent(&mut self, now: Instant, bytes: usize) {
        self.under_way.push_back((now, bytes, self.under_way.is_empty()));
        self.quiet_at.get_or_insert(now + QUIET_EVERY);
    }

    pub fn answered(&mut self, now: Instant) {
        let Some((sent, bytes, was_alone)) = self.under_way.pop_front() else { return };
        self.slowest = self.slowest.max(now - sent);
        if was_alone {
            // Its delay and its speed can't be told apart, but the speed is at least this.
            let took = now - sent;
            self.raise_speed(bytes as f64 / took.as_secs_f64().max(0.001));
            let sending = Duration::from_secs_f64(bytes as f64 / self.speed);
            self.delays.rotate_right(1);
            self.delays[0] = Some(took.saturating_sub(sending));
        } else if let Some((sent_before, answered_before)) = self.last_answer
            && bytes >= TELLING
        {
            let gap = now - answered_before;
            let speed = bytes as f64 / gap.as_secs_f64().max(0.001);
            // If the gap between two pictures grew on the way, the second one had to wait for the
            // first, so the gap shows the speed. Otherwise the connection may have been idle.
            if gap > (sent - sent_before) * 4 / 3 + Duration::from_millis(5) {
                self.speed = ((self.speed + speed.min(self.speed * 2.0)) / 2.0).max(SLOWEST);
            } else {
                self.raise_speed(speed);
            }
        }
        self.last_answer = Some((sent, now));
        if self.under_way.is_empty() {
            self.quiet_at = None;
        }
    }

    pub fn is_quiet(&self) -> bool {
        self.under_way.is_empty()
    }

    /// Slowly, because answers sometimes bunch up on the way, which looks like a fast connection.
    fn raise_speed(&mut self, speed: f64) {
        self.speed = self.speed.max(speed.min(self.speed * 1.1)).min(FASTEST);
    }

    /// How long an answer takes when nothing else is under way.
    fn delay(&self) -> Duration {
        self.delays.iter().flatten().min().copied().unwrap_or(Duration::from_millis(60))
    }

    /// Whether another picture may be sent now.
    pub fn has_room(&self, now: Instant) -> bool {
        if self.under_way.is_empty() {
            return true;
        }
        let bytes: usize = self.under_way.iter().map(|(_, bytes, _)| bytes).sum();
        // Two that follow each other show the speed, so always allow the second.
        self.quiet_at.is_none_or(|at| now < at)
            && self.under_way.len() < MOST_PICTURES
            && (self.under_way.len() < 2
                || (bytes as f64) < self.speed * (self.delay() + SPARE).as_secs_f64())
    }

    /// The quality for a change of this many pixels.
    pub fn quality(&self, pixels: usize) -> u8 {
        let good = pixels as f64 * self.detail;
        let share = self.speed * WHOLE_CHANGE.as_secs_f64() / good.max(1.0);
        ((f64::from(GOOD) * share) as u8).clamp(LOWEST, GOOD)
    }

    /// How many pixels fit into one picture.
    pub fn pixels(&self, quality: u8) -> usize {
        let fitting = self.speed * TURN.as_secs_f64() / (self.detail * weight(quality));
        let fewest = if quality >= SHARP { FEWEST_SHARP_PIXELS } else { FEWEST_PIXELS };
        (fitting as usize).max(fewest)
    }

    /// Learns from a compressed picture how much detail the screen shows.
    pub fn compressed(&mut self, pixels: usize, quality: u8, bytes: usize) {
        if pixels >= 16_000 {
            let detail = bytes as f64 / pixels as f64 / weight(quality);
            self.detail = ((self.detail + detail) / 2.0).clamp(0.01, 2.0);
        }
    }

    /// For the log: megabits per second, the usual and the slowest delay in milliseconds.
    pub fn report(&mut self) -> (f64, u128, u128) {
        let slowest = std::mem::take(&mut self.slowest);
        (self.speed * 8e-6, self.delay().as_millis(), slowest.as_millis())
    }
}

#[cfg(test)]
impl Pace {
    /// For a connection that carries this many bytes per second.
    pub fn with_speed(speed: f64) -> Self {
        Self { speed, ..Self::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connection whose queue never loses anything, as on a phone.
    struct Phone {
        now: Instant,
        pace: Pace,
        delay: Duration,
        bytes_per_ms: usize,
        /// When the connection has finished sending what it has.
        free_at: Instant,
        answers: VecDeque<Instant>,
        queue: Duration,
        /// Up to how many milliseconds an answer comes later than it should.
        jitter: u64,
        dice: u64,
    }

    impl Phone {
        fn new(delay_ms: u64, bytes_per_ms: usize) -> Self {
            let now = Instant::now();
            Self {
                now,
                pace: Pace::default(),
                delay: Duration::from_millis(delay_ms),
                bytes_per_ms,
                free_at: now,
                answers: VecDeque::new(),
                queue: Duration::ZERO,
                jitter: 0,
                dice: 7,
            }
        }

        /// A mobile connection varies all the time, and stops for a moment now and then.
        fn unsteady(mut self) -> Self {
            self.jitter = 30;
            self
        }

        fn late(&mut self) -> Duration {
            if self.jitter == 0 {
                return Duration::ZERO;
            }
            self.dice = self.dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let (roll, pause) = (self.dice >> 33, self.dice >> 20 & 63 == 0);
            Duration::from_millis(roll % self.jitter + if pause { 300 } else { 0 })
        }

        /// Shows a screen that never stops moving. Returns the share of the connection it uses.
        fn watch(&mut self, seconds: u64) -> f64 {
            self.queue = Duration::ZERO;
            let (end, mut used) = (self.now + Duration::from_secs(seconds), 0);
            while self.now < end {
                while self.answers.front().is_some_and(|at| *at <= self.now) {
                    self.answers.pop_front();
                    self.pace.answered(self.now);
                }
                if self.pace.has_room(self.now) {
                    let quality = self.pace.quality(2_000_000);
                    let pixels = self.pace.pixels(quality).min(2_000_000);
                    let bytes = (pixels as f64 * 0.1 * weight(quality)) as usize;
                    self.pace.compressed(pixels, quality, bytes);
                    self.pace.sent(self.now, bytes);
                    self.queue = self.queue.max(self.free_at.saturating_duration_since(self.now));
                    let sending = Duration::from_micros((bytes * 1000 / self.bytes_per_ms) as u64);
                    self.free_at = self.free_at.max(self.now) + sending;
                    let answer = self.free_at + self.delay + self.late();
                    // Answers never overtake each other.
                    self.answers.push_back(self.answers.back().map_or(answer, |&a| a.max(answer)));
                    used += bytes;
                }
                self.now += Duration::from_millis(1);
            }
            used as f64 / (self.bytes_per_ms as f64 * 1000.0 * seconds as f64)
        }
    }

    const CONNECTIONS: [(u64, usize); 5] =
        [(20, 5_000), (60, 1_250), (90, 375), (60, 125), (300, 500)];

    #[test]
    fn uses_most_of_the_connection_without_a_long_queue() {
        for (delay, bytes_per_ms) in CONNECTIONS {
            for unsteady in [false, true] {
                let phone = Phone::new(delay, bytes_per_ms);
                let mut phone = if unsteady { phone.unsteady() } else { phone };
                phone.watch(5);
                let used = phone.watch(30);
                let name = format!("{delay} ms, {bytes_per_ms} kB/s, unsteady: {unsteady}");
                assert!(used > 0.5, "{name}: used only {used:.2}");
                // A distant phone gets several pictures at once after a quiet moment.
                let limit = Duration::from_millis(200.max(delay * 3 / 2));
                assert!(phone.queue < limit, "{name}: {:?}", phone.queue);
            }
        }
    }

    #[test]
    fn recovers_when_the_phone_moves_to_a_more_distant_network() {
        let mut phone = Phone::new(30, 1_250).unsteady();
        phone.watch(10);
        phone.delay = Duration::from_millis(250);
        phone.watch(12);
        let used = phone.watch(20);
        assert!(used > 0.5, "used only {used:.2}");
    }

    #[test]
    fn the_queue_does_not_grow_over_minutes() {
        let mut phone = Phone::new(60, 375).unsteady();
        phone.watch(10);
        for minute in 1..=10 {
            phone.watch(60);
            assert!(phone.queue < Duration::from_millis(150), "{minute}: {:?}", phone.queue);
        }
    }

    #[test]
    fn follows_a_connection_that_gets_slower_and_faster() {
        let mut phone = Phone::new(60, 1_250);
        phone.watch(5);
        phone.bytes_per_ms = 100;
        phone.watch(3);
        assert!(phone.watch(10) > 0.5);
        assert!(phone.queue < Duration::from_millis(200), "{:?}", phone.queue);
        phone.bytes_per_ms = 2_500;
        phone.watch(5);
        assert!(phone.watch(10) > 0.5);
    }

    #[test]
    fn stops_when_the_phone_stops_answering() {
        let mut pace = Pace::default();
        let now = Instant::now();
        let mut bytes = 0;
        while pace.has_room(now) {
            pace.sent(now, 20_000);
            bytes += 20_000;
            assert!(bytes < 1_000_000, "it never stops");
        }
        assert!(!pace.has_room(now + Duration::from_secs(60)));
    }

    #[test]
    fn small_changes_are_good_and_large_ones_fit_the_connection() {
        let fast = Pace::with_speed(1e6);
        assert_eq!(fast.quality(64 * 64), GOOD);
        let slow = Pace::with_speed(1.2e5);
        assert_eq!(slow.quality(64 * 64), GOOD);
        assert_eq!(slow.quality(2_000_000), LOWEST);
        assert!(slow.pixels(LOWEST) < 200_000, "{}", slow.pixels(LOWEST));
    }
}
