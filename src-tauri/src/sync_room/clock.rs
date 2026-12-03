//! How far the host's wall clock is from ours, so a guest can tell how old a
//! playback position is. Guest heartbeats carry their send time; the host
//! sends it back in its own heartbeat with the time it heard it. That is the
//! NTP exchange: the time the host held the echo cancels out.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// A guest heartbeat, as the host heard it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClockEcho {
    pub user_id: String,
    pub sent_ms: u64,
    pub received_ms: u64,
}

/// Host side: the latest heartbeat of each guest, waiting to be sent back.
#[derive(Default)]
pub(crate) struct PendingEchoes(HashMap<String, (u64, u64)>);

impl PendingEchoes {
    pub(crate) fn heard(&mut self, member_id: &str, sent_ms: u64, received_ms: u64) {
        self.0.insert(member_id.to_string(), (sent_ms, received_ms));
    }

    pub(crate) fn take(&mut self) -> Vec<ClockEcho> {
        self.0
            .drain()
            .map(|(user_id, (sent_ms, received_ms))| ClockEcho { user_id, sent_ms, received_ms })
            .collect()
    }
}

/// Exchanges kept; the one with the shortest round trip is used.
const SAMPLES: usize = 8;
/// A slower round trip says too little about the clocks to be used.
const MAX_DELAY_MS: i64 = 4000;
/// Disagreement beyond what the round trips allow that means a clock was set.
const STEP_MARGIN_MS: i64 = 50;

/// Guest side. Belongs to one session: another host has another clock.
#[derive(Default)]
pub(crate) struct ClockSync {
    session: u64,
    /// `(round trip, host clock - our clock)`.
    samples: VecDeque<(i64, i64)>,
}

impl ClockSync {
    /// `sent` and `back` are on our clock, `heard` and `replied` on the host's.
    pub(crate) fn add(&mut self, session: u64, sent: u64, heard: u64, replied: u64, back: u64) {
        let [t0, t1, t2, t3] = [sent, heard, replied, back].map(|t| i64::try_from(t).unwrap_or(i64::MAX / 4));
        let delay = (t3 - t0).saturating_sub(t2 - t1);
        if !(0..=MAX_DELAY_MS).contains(&delay) {
            return;
        }
        let offset = ((t1 - t0) + (t2 - t3)) / 2;
        let stepped = self
            .best()
            .is_some_and(|(d, o)| (offset - o).abs() > (delay + d) / 2 + STEP_MARGIN_MS);
        if self.session != session || stepped {
            self.session = session;
            self.samples.clear();
        }
        self.samples.push_back((delay, offset));
        if self.samples.len() > SAMPLES {
            self.samples.pop_front();
        }
    }

    pub(crate) fn offset_ms(&self, session: u64) -> Option<i64> {
        (self.session == session).then(|| self.best()).flatten().map(|(_, offset)| offset)
    }

    fn best(&self) -> Option<(i64, i64)> {
        self.samples.iter().copied().min_by_key(|(delay, _)| *delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Host clock 3000 ms ahead; `out` and `back` are one-way delays.
    fn exchange(clock: &mut ClockSync, at: u64, ahead: u64, out: u64, held: u64, back: u64) {
        let heard = at + out + ahead;
        clock.add(1, at, heard, heard + held, at + out + held + back);
    }

    #[test]
    fn test_offset_ignores_how_long_the_host_held_the_echo() {
        let mut clock = ClockSync::default();
        assert_eq!(clock.offset_ms(1), None);
        exchange(&mut clock, 1_000_000, 3000, 150, 4900, 150);
        assert_eq!(clock.offset_ms(1), Some(3000));
    }

    #[test]
    fn test_the_fastest_round_trip_wins() {
        let mut clock = ClockSync::default();
        exchange(&mut clock, 1_000_000, 3000, 40, 100, 40);
        exchange(&mut clock, 1_005_000, 3000, 400, 100, 40);
        assert_eq!(clock.offset_ms(1), Some(3000));
    }

    #[test]
    fn test_a_set_clock_and_a_new_session_start_over() {
        let mut clock = ClockSync::default();
        exchange(&mut clock, 1_000_000, 3000, 20, 100, 20);
        exchange(&mut clock, 1_005_000, 9000, 60, 100, 60);
        assert_eq!(clock.offset_ms(1), Some(9000));
        assert_eq!(clock.offset_ms(2), None);
    }

    #[test]
    fn test_nonsense_times_are_ignored() {
        let mut clock = ClockSync::default();
        clock.add(1, 100, u64::MAX, 0, 50);
        clock.add(1, 100, 100, 100, 0);
        clock.add(1, 0, 0, 0, MAX_DELAY_MS as u64 + 1);
        assert_eq!(clock.offset_ms(1), None);
    }
}
