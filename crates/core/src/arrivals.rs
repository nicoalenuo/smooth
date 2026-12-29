//! What has just joined the pill, so that it can say so once.
use std::time::{Duration, Instant};

/// How long something that often shows up for a blink has to stay before it is told.
const STAYS: Duration = Duration::from_secs(1);
/// How long that has to be gone before it is told again.
const AWAY: Duration = Duration::from_secs(10);
/// What is there this soon after the first look was there before.
const START: Duration = Duration::from_secs(10);

struct Known<K> {
    key: K,
    flickers: bool,
    since: Instant,
    told: bool,
    left: Option<Instant>,
}
pub struct Arrivals<K> {
    first: Option<Instant>,
    known: Vec<Known<K>>,
}
impl<K> Default for Arrivals<K> {
    fn default() -> Self {
        Self { first: None, known: vec![] }
    }
}
impl<K: Clone + PartialEq> Arrivals<K> {
    /// Was it told, or there from the start?
    pub fn knows(&self, key: &K) -> bool {
        self.known.iter().any(|k| k.key == *key && k.told)
    }
    /// All that is there now, and whether it is of a kind that comes and goes by itself. Returns what is to be told, and in
    /// how long to look again if something has yet to prove that it stays.
    pub fn look(&mut self, there: &[(K, bool)], now: Instant) -> (Vec<K>, Option<Duration>) {
        let first = *self.first.get_or_insert(now);
        self.known.retain_mut(|k| {
            if k.left.is_some_and(|t| now - t >= AWAY) {
                return false;
            }
            if there.iter().any(|t| t.0 == k.key) {
                k.left = None;
                return true;
            }
            k.left.get_or_insert(now);
            k.flickers && k.told
        });
        for (key, flickers) in there {
            if !self.known.iter().any(|k| k.key == *key) {
                self.known.push(Known { key: key.clone(), flickers: *flickers, since: now, told: now - first < START, left: None });
            }
        }
        let (mut tell, mut wait) = (vec![], None::<Duration>);
        for k in self.known.iter_mut().filter(|k| !k.told) {
            let left = if k.flickers { STAYS.saturating_sub(now - k.since) } else { Duration::ZERO };
            if left.is_zero() {
                k.told = true;
                tell.push(k.key.clone());
            } else {
                wait = Some(wait.map_or(left, |w| w.min(left)));
            }
        }
        (tell, wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is told of `there` at each of these moments, in milliseconds after the start.
    fn told(flickers: bool, looks: &[(u64, &[char])]) -> Vec<String> {
        let start = Instant::now();
        let mut a = Arrivals::default();
        a.look(&[], start);
        looks.iter().map(|(at, there)| a.look(&there.iter().map(|c| (*c, flickers)).collect::<Vec<_>>(), start + Duration::from_millis(*at)).0.into_iter().collect()).collect()
    }
    #[test]
    fn each_is_told_once() {
        assert_eq!(told(false, &[(20_000, &['a']), (20_100, &['a', 'b']), (90_000, &['b', 'a'])]), ["a", "b", ""]);
        assert_eq!(told(false, &[(20_000, &['a']), (20_100, &[]), (20_200, &['a'])]), ["a", "", "a"], "it has begun anew");
        assert_eq!(told(false, &[(500, &['a']), (20_000, &['a'])]), ["", ""], "it was there before us");
    }
    #[test]
    fn what_flickers_has_to_stay() {
        assert_eq!(told(true, &[(20_000, &['a']), (20_500, &['a']), (21_000, &['a'])]), ["", "", "a"]);
        assert_eq!(told(true, &[(20_000, &['a']), (20_500, &[]), (21_000, &['a']), (22_000, &['a'])]), ["", "", "", "a"], "a blink does not count");
        assert_eq!(told(true, &[(20_000, &['a']), (21_000, &['a']), (22_000, &[]), (25_000, &['a']), (27_000, &['a'])]), ["", "a", "", "", ""], "soon back");
        assert_eq!(told(true, &[(20_000, &['a']), (21_000, &['a']), (22_000, &[]), (40_000, &['a']), (41_000, &['a'])]), ["", "a", "", "", "a"]);
    }
    #[test]
    fn says_when_to_look_again() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut a = Arrivals::default();
        a.look(&[], start);
        assert_eq!(a.look(&[('a', true)], at(20_000)), (vec![], Some(STAYS)));
        assert!(!a.knows(&'a'));
        assert_eq!(a.look(&[('a', true)], at(20_400)), (vec![], Some(Duration::from_millis(600))));
        assert_eq!(a.look(&[('a', true)], at(21_000)), (vec!['a'], None));
        assert!(a.knows(&'a'));
    }
}
