import { describe, expect, test } from 'bun:test';
import { CatchUpWatch, computeSyncAction, DriftReport, TransitEstimator } from '../plugins/sync-room';

// A guest following a host through a simulated link and player, so that
// convergence is checked the same way every run. The player's costs are the
// ones measured with two real YouTube Music players: a seek lands about
// 0.25 s behind, and a change of playbackRate can lose playback time.
interface Link {
  latencyMs: number;
  jitterMs: number;
  /** Guest clock minus host clock. */
  skewMs: number;
  /** Whether the backend measured the clock offset, and how far off. */
  offsetErrorMs: number | null;
  rateChangeCostSecs: number;
}

const SEEK_LAG_SECS = 0.25;

/** Guest position minus host position (s), once a second. */
function simulate(link: Link, startOffsetSecs: number, seconds = 60): number[] {
  let seed = 7;
  const random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
  const transit = new TransitEstimator();
  let guest = 100 + startOffsetSecs;
  let rate = 1;
  let correcting = false;
  let clock = 0;
  const offsets: number[] = [];
  const advance = (to: number) => {
    guest += ((to - clock) / 1000) * rate;
    clock = to;
  };

  for (let i = 1; i <= seconds; i++) {
    const sent = i * 1000;
    const arrives = sent + link.latencyMs + random() * link.jitterMs;
    advance(arrives);
    const payload = { video_id: 'AAAAAAAAAA1', title: '', artist: '', is_playing: true, timestamp_ms: sent, current_time_secs: 100 + sent / 1000 };
    const estimated = transit.transitSecs(sent, arrives + link.skewMs);
    const secs = link.offsetErrorMs === null ? estimated : (arrives - sent + link.offsetErrorMs) / 1000;
    const reported = guest + (random() - 0.5) * 0.04;
    const action = computeSyncAction(payload, { videoId: 'AAAAAAAAAA1', paused: false, currentTime: reported, duration: 600, correcting }, secs);
    if (action.seekTo !== null) {
      guest = action.seekTo - SEEK_LAG_SECS;
      rate = 1;
      correcting = false;
    } else {
      if (action.playbackRate !== rate) guest -= link.rateChangeCostSecs;
      rate = action.playbackRate;
      correcting = rate !== 1;
    }
    offsets.push(guest - (100 + clock / 1000));
  }
  return offsets;
}

const settled = (offsets: number[]) => offsets.slice(20);
const worst = (offsets: number[]) => Math.max(...offsets.map(Math.abs));

const lan: Link = { latencyMs: 5, jitterMs: 10, skewMs: 30_000, offsetErrorMs: 3, rateChangeCostSecs: 0.01 };
const mqtt: Link = { latencyMs: 150, jitterMs: 100, skewMs: -4_000, offsetErrorMs: 25, rateChangeCostSecs: 0.02 };

describe('guest drift, simulated', () => {
  for (const [name, link] of [['LAN', lan], ['MQTT', mqtt]] as const) {
    // Regression: nothing under 250 ms was ever corrected, so a guest that
    // started or seeked 200 ms late stayed there.
    for (const start of [-0.22, 0.22, -1.2, 1.2, -30]) {
      test(`${name}: from ${start} s to within 100 ms, and stays`, () => {
        expect(worst(settled(simulate(link, start)))).toBeLessThan(0.1);
      });
    }
  }

  // With an audio device a change cost up to 50 ms. With none it cost up to
  // 200 ms, and no controller driven by playbackRate settles well there.
  test('a player that loses 50 ms on every rate change still converges', () => {
    expect(worst(settled(simulate({ ...mqtt, rateChangeCostSecs: 0.05 }, -1.2, 120)))).toBeLessThan(0.15);
  });

  // Without the measured offset the fastest delivery can't be seen.
  test('before the clock is measured the guest is behind by the latency', () => {
    const offsets = settled(simulate({ ...mqtt, offsetErrorMs: null }, -1.2));
    expect(worst(offsets)).toBeLessThan(0.25);
    expect(offsets.reduce((a, b) => a + b, 0) / offsets.length).toBeLessThan(-0.1);
  });
});

describe('CatchUpWatch', () => {
  // A player seen reporting 1.1x while it played at 1.0x, a second behind.
  const run = (driftAt: (second: number) => number, seconds: number) => {
    const watch = new CatchUpWatch();
    const seeks: number[] = [];
    for (let s = 0; s <= seconds; s++) if (watch.stalled(driftAt(s), 1.1, s * 1000)) seeks.push(s);
    return seeks;
  };

  test('a catch-up with no effect becomes a seek, but not over and over', () => {
    expect(run(() => 1.04, 40)).toEqual([5, 26]);
  });

  test('a catch-up that works, or is nearly there, is left alone', () => {
    expect(run((s) => 1.5 - s * 0.08, 15)).toEqual([]);
    expect(run(() => 0.2, 30)).toEqual([]);
  });
});

describe('DriftReport', () => {
  test('summarizes half a minute without naming anything', () => {
    const report = new DriftReport();
    let line: string | null = null;
    for (let i = 0; i <= 30; i++) line = report.record(i === 0 ? 5 : 0.04, i === 0, true, i * 1000);
    expect(line).toBe('guest: drift median 40 ms, p95 40 ms, 1 seeks, host clock measured');
    expect(report.record(0.04, false, true, 31_000)).toBeNull();
  });
});
