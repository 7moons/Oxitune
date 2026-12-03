import { afterEach, describe, expect, test } from 'bun:test';
import { PlayerBridge } from '../preload/bridge';

// Media keys, MPRIS, the phone remote, the tray and Listen Together all end
// in these two calls.
describe('PlayerBridge play and pause', () => {
  const saved = (globalThis as any).document;
  afterEach(() => {
    (globalThis as any).document = saved;
  });

  const page = (paused: boolean, withPlayer = true) => {
    const calls: string[] = [];
    const video = { paused, play: () => Promise.resolve(void calls.push('video.play')), pause: () => calls.push('video.pause') };
    const player = withPlayer ? { playVideo: () => calls.push('playVideo'), pauseVideo: () => calls.push('pauseVideo') } : null;
    const button = { click: () => calls.push('button') };
    (globalThis as any).document = {
      getElementById: () => player,
      querySelector: (selector: string) => (selector.includes('play-pause') ? button : video)
    };
    return calls;
  };

  // Regression: a click on YTM's button didn't resume after a hand-over.
  test('go to the player, never to the button', () => {
    let calls = page(true);
    PlayerBridge.play();
    PlayerBridge.playPause();
    PlayerBridge.pause();
    expect(calls).toEqual(['playVideo', 'playVideo']);

    calls = page(false);
    PlayerBridge.pause();
    PlayerBridge.playPause();
    PlayerBridge.play();
    expect(calls).toEqual(['pauseVideo', 'pauseVideo']);
  });

  test('without the player API, the video element', () => {
    const calls = page(true, false);
    PlayerBridge.play();
    expect(calls).toEqual(['video.play']);
  });
});
