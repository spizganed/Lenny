//! The phone's clock on the PC, from ping and pong.

use std::collections::VecDeque;

const KEEP: usize = 16;

/// Trusts the fastest of the last round trips: a queue only adds delay, so
/// the fastest one has the smallest error.
#[derive(Default)]
pub struct Clock {
    /// Round trip and offset, microseconds.
    samples: VecDeque<(i64, i64)>,
}

impl Clock {
    /// `t1` ping sent and `t3` pong received (PC clock), `t2` phone clock.
    pub fn add(&mut self, t1: i64, t2: i64, t3: i64) {
        let rtt = t3 - t1;
        if rtt < 0 {
            return;
        }
        if self.samples.len() == KEEP {
            self.samples.pop_front();
        }
        self.samples.push_back((rtt, t2 - (t1 + rtt / 2)));
    }

    /// Phone time to PC time. `None` before the first pong.
    pub fn to_local(&self, phone_us: i64) -> Option<i64> {
        self.samples.iter().min().map(|(_, offset)| phone_us - offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_round_trips_do_not_move_the_clock() {
        let mut c = Clock::default();
        assert_eq!(c.to_local(5), None);
        c.add(1_000, 501_500, 2_000); // offset 500 000, even both ways
        c.add(3_000, 583_000, 84_000); // 80 ms stuck on the way there
        assert_eq!(c.to_local(501_500), Some(1_500));
    }
}
