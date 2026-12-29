//! What the log says about a connection, so that a slow one can be traced to the network, the phone
//! or the Mac.

use std::fmt;
use std::time::Duration;

use tokio::time::Instant;

/// How the phone reaches this Mac.
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Direct,
    /// Through one of the user's own devices.
    OwnRelay,
    /// Through one of Tailscale's servers. They are shared and limited, so this may be slow.
    SharedRelay(String),
}

impl fmt::Display for Route {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Direct => write!(to, "direct"),
            Self::OwnRelay => write!(to, "through your own relay"),
            Self::SharedRelay(place) => write!(to, "through Tailscale's shared relay ({place})"),
        }
    }
}

/// Reads what `tailscale ping` prints. `None` when there was no answer.
pub fn read_ping(output: &str) -> Option<(Route, Duration)> {
    let line = output.lines().find(|line| line.starts_with("pong from "))?;
    let (way, delay) = line.rsplit_once(" via ")?.1.rsplit_once(" in ")?;
    let milliseconds = match delay.strip_suffix("ms") {
        Some(number) => number.parse::<f64>().ok()?,
        None => delay.strip_suffix('s')?.parse::<f64>().ok()? * 1000.0,
    };
    let route = match way.strip_prefix("DERP(") {
        Some(place) => Route::SharedRelay(place.trim_end_matches(')').into()),
        None if way.starts_with("peer-relay(") => Route::OwnRelay,
        None => Route::Direct,
    };
    Some((route, Duration::try_from_secs_f64(milliseconds / 1000.0).ok()?))
}

/// Collects what one line of the log needs.
#[derive(Default)]
pub struct Report {
    /// The last check's result. The outer `None` means that there was no check yet.
    route: Option<Option<Route>>,
    checks: usize,
    direct: usize,
    network: Vec<Duration>,
    /// When a key was sent that the Mac hasn't answered with a change yet.
    key_at: Option<Instant>,
    keys: Vec<Duration>,
    /// The longest time it took to read and compress a picture.
    slowest_picture: Duration,
}

impl Report {
    /// Notes the result of a check. Returns what to log when the route is another one than before.
    pub fn pinged(&mut self, answer: Option<(Route, Duration)>) -> Option<String> {
        self.checks += 1;
        let route = answer.map(|(route, delay)| {
            self.direct += usize::from(route == Route::Direct);
            self.network.push(delay);
            route
        });
        if self.route.as_ref() == Some(&route) {
            return None;
        }
        let text = route.as_ref().map_or("no answer".into(), Route::to_string);
        self.route = Some(route);
        Some(text)
    }

    pub fn key_sent(&mut self, now: Instant) {
        self.key_at.get_or_insert(now);
    }

    pub fn mac_changed(&mut self, now: Instant) {
        if let Some(sent) = self.key_at.take() {
            self.keys.push(now - sent);
        }
    }

    pub fn prepared(&mut self, took: Duration) {
        self.slowest_picture = self.slowest_picture.max(took);
    }

    /// Describes everything since the last time.
    pub fn take(&mut self) -> String {
        let network = match usual_and_worst(&mut self.network) {
            Some(times) => format!(
                "{times}, {} of {} checks direct, {} without answer",
                self.direct,
                self.checks,
                self.checks - self.network.len()
            ),
            None if self.checks > 0 => "no answer".into(),
            None => "not checked".into(),
        };
        let keys = usual_and_worst(&mut self.keys)
            .map_or("no keys".into(), |times| format!("shows a key after {times}"));
        let pictures = self.slowest_picture.as_millis();
        *self = Self { route: self.route.take(), key_at: self.key_at, ..Self::default() };
        format!("Network: {network}. Mac: {keys}, pictures ready within {pictures} ms.")
    }
}

fn usual_and_worst(times: &mut [Duration]) -> Option<String> {
    times.sort();
    let (usual, worst) = (times.get(times.len().checked_sub(1)? / 2)?, times.last()?);
    Some(format!("{} ms, at worst {} ms", usual.as_millis(), worst.as_millis()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    #[test]
    fn reads_the_route_and_the_delay_from_a_ping() {
        // As Tailscale 1.106.7 prints them. The third is from its documentation.
        for (output, expected) in [
            (
                "pong from poco (100.64.0.7) via DERP(sin) in 56ms\n",
                Some((Route::SharedRelay("sin".into()), ms(56))),
            ),
            (
                "pong from poco (100.64.0.7) via 203.0.113.9:33221 in 34ms\n",
                Some((Route::Direct, ms(34))),
            ),
            (
                "pong from poco (100.64.0.7) via peer-relay(203.0.113.5:40000:vni:7) in 21ms\n",
                Some((Route::OwnRelay, ms(21))),
            ),
            (
                "pong from poco (100.64.0.7) via [2001:db8::9]:41641 in 1.234s\n",
                Some((Route::Direct, ms(1234))),
            ),
            ("ping \"100.64.0.7\" timed out\nno reply\n", None),
            ("", None),
        ] {
            assert_eq!(read_ping(output), expected, "{output}");
        }
    }

    #[test]
    fn says_at_once_when_the_route_changes_but_not_when_it_stays() {
        let mut report = Report::default();
        let relay = Route::SharedRelay("sin".into());
        assert_eq!(report.pinged(Some((Route::Direct, ms(30)))).unwrap(), "direct");
        assert_eq!(report.pinged(Some((Route::Direct, ms(35)))), None);
        assert_eq!(
            report.pinged(Some((relay.clone(), ms(60)))).unwrap(),
            "through Tailscale's shared relay (sin)"
        );
        assert_eq!(report.pinged(Some((relay, ms(60)))), None);
        assert_eq!(report.pinged(None).unwrap(), "no answer");
        assert_eq!(report.pinged(None), None);
        assert_eq!(
            report.pinged(Some((Route::OwnRelay, ms(20)))).unwrap(),
            "through your own relay"
        );
    }

    #[test]
    fn sums_up_the_network_and_starts_again_after_every_report() {
        let mut report = Report::default();
        for delay in [30, 34, 90] {
            report.pinged(Some((Route::Direct, ms(delay))));
        }
        report.pinged(Some((Route::SharedRelay("sin".into()), ms(200))));
        report.pinged(None);
        let text = report.take();
        assert!(
            text.contains(
                "Network: 34 ms, at worst 200 ms, 3 of 5 checks direct, 1 without answer"
            ),
            "{text}"
        );
        assert!(report.take().contains("Network: not checked"));
    }

    #[test]
    fn tells_how_long_the_mac_takes_to_show_a_key() {
        let mut report = Report::default();
        let start = Instant::now();
        // The second key is typed before the Mac has shown the first.
        report.key_sent(start);
        report.key_sent(start + ms(10));
        report.mac_changed(start + ms(25));
        // A change without a key says nothing.
        report.mac_changed(start + ms(5000));
        report.prepared(ms(12));
        report.prepared(ms(7));
        let text = report.take();
        assert!(text.contains("Mac: shows a key after 25 ms, at worst 25 ms"), "{text}");
        assert!(text.contains("pictures ready within 12 ms"), "{text}");
        assert!(report.take().contains("Mac: no keys"), "nothing is left from before");
    }
}
