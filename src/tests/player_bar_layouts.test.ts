import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PlayerBridge } from '../preload/bridge';
import { PlayerObserver } from '../preload/observer';
import { getPlayerVolumePercent, setPlayerVolumePercent } from '../preload/playerVolume';
import { TIP_STEPS } from '../preload/ui/tips';
import { pipMountPoint } from '../plugins/pip';
import { guestControlFor, isNextButton } from '../plugins/sync-room';
import { AMBIENT_THEME_CSS, BASE_THEME_CSS } from '../plugins/themes/presets';
import { FakeElement, loadFixture } from './fixtures/dom';

// YouTube Music serves two player bars, picked per visitor: `ytmusic-player-bar`
// and the newer `ytmusic-miniplayer` with `ytmusic-wiz-player-controls`.
const LAYOUTS = {
  old: {
    fixture: 'player-bar-old',
    next: 'ytmusic-player-bar .next-button',
    previous: 'ytmusic-player-bar .previous-button',
    playPause: '#play-pause-button',
    like: '#button-shape-like button',
    dislike: '#button-shape-dislike button',
    shuffle: 'ytmusic-player-bar .shuffle',
    repeat: 'ytmusic-player-bar .repeat',
    mute: 'ytmusic-player-bar .volume',
    slider: '#volume-slider',
    bar: 'ytmusic-player-bar',
    pipParent: '.middle-controls-buttons'
  },
  new: {
    fixture: 'player-bar-new',
    next: '.ytmusicPlayerControlsNextButton button',
    previous: '.ytmusicPlayerControlsPreviousButton button',
    playPause: '.ytmusicPlayerControlsPlayPauseButton button',
    like: 'like-button-view-model button',
    dislike: 'dislike-button-view-model button',
    shuffle: '.ytmusicPlayerControlsShuffleButton button',
    repeat: '.ytmusicPlayerControlsRepeatButton button',
    mute: '.ytMusicMiniPlayerMuteButton button',
    slider: '.ytMusicMiniPlayerVolumeWrapper input',
    bar: 'ytmusic-miniplayer',
    pipParent: '.ytMusicMiniPlayerRightSection'
  }
} as const;

const globals = ['document', 'window', 'navigator'] as const;
const originals = globals.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));
const setGlobal = (name: string, value: unknown) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });

afterEach(() => {
  globals.forEach((name, i) => {
    const descriptor = originals[i];
    if (descriptor) Object.defineProperty(globalThis, name, descriptor);
    else Reflect.deleteProperty(globalThis, name);
  });
});

for (const [layout, s] of Object.entries(LAYOUTS)) {
  describe(`${layout} player bar`, () => {
    let page: ReturnType<typeof loadFixture>;
    let video: { muted: boolean; paused: boolean; volume: number; currentTime: number; duration: number; ended: boolean };

    beforeEach(() => {
      page = loadFixture(s.fixture);
      video = { muted: false, paused: false, volume: 1, currentTime: 0, duration: NaN, ended: false };
      setGlobal('document', {
        querySelector: (q: string) => (q === 'video' || q.startsWith('video,') ? video : page.querySelector(q)),
        getElementById: (id: string) => page.getElementById(id)
      });
      setGlobal('window', { location: { search: '' } });
      setGlobal('navigator', {});
    });

    const clicked = () => page.querySelectorAll('button, yt-icon-button').filter((el) => el.clicks);
    const press = (action: () => void, selector: string) => {
      action();
      expect(page.get(selector).clicks).toBe(1);
      expect(clicked()).toEqual([page.get(selector)]);
    };

    test('next, previous', () => {
      press(() => PlayerBridge.next(), s.next);
      page.get(s.next).clicks = 0;
      press(() => PlayerBridge.previous(), s.previous);
    });

    test('like and dislike', () => {
      press(() => PlayerBridge.toggleLike(), s.like);
      page.get(s.like).clicks = 0;
      press(() => PlayerBridge.toggleDislike(), s.dislike);
    });

    test('play/pause falls back to the bar’s button without a video', () => {
      setGlobal('document', { querySelector: (q: string) => (q.startsWith('video') || q.startsWith('.html5') ? null : page.querySelector(q)) });
      press(() => PlayerBridge.playPause(), s.playPause);
    });

    test('shuffle', () => press(() => PlayerBridge.toggleShuffle(), s.shuffle));
    test('repeat', () => press(() => PlayerBridge.cycleRepeat(), s.repeat));

    test('mute presses the bar’s own button', () => {
      PlayerBridge.toggleMute();
      expect(page.get(s.mute).clicks + page.querySelectorAll(`${s.mute} button`).reduce((n, el) => n + el.clicks, 0)).toBe(1);
    });

    test('like state', () => {
      expect(PlayerBridge.getLikeStatus()).toBe('none');
      const set = (which: 'LIKE' | 'DISLIKE') => {
        if (layout === 'old') page.get('ytmusic-like-button-renderer').setAttribute('like-status', which);
        else {
          page.get(s.like).setAttribute('aria-pressed', String(which === 'LIKE'));
          page.get(s.dislike).setAttribute('aria-pressed', String(which === 'DISLIKE'));
        }
      };
      set('LIKE');
      expect(PlayerBridge.getLikeStatus()).toBe('like');
      set('DISLIKE');
      expect(PlayerBridge.getLikeStatus()).toBe('dislike');
    });

    test('repeat mode and shuffle state', () => {
      expect(PlayerBridge.getRepeatMode()).toBe('none');
      expect(PlayerBridge.isShuffleOn()).toBe(false);
      if (layout === 'old') {
        page.get(s.bar).setAttribute('repeat-mode', 'ONE');
        page.get(s.bar).setAttribute('shuffle-on', '');
      } else {
        // The new bar only says "pressed"; the mode is in the queue's store.
        const queue = page.get('ytmusic-player-queue') as FakeElement & { queue?: unknown };
        queue.queue = { store: { store: { getState: () => ({ queue: { repeatMode: 'ONE' } }) } } };
        page.get(s.shuffle).setAttribute('aria-pressed', 'true');
      }
      expect(PlayerBridge.getRepeatMode()).toBe('one');
      expect(PlayerBridge.isShuffleOn()).toBe(true);
    });

    test('volume goes through the bar’s slider', () => {
      const slider = page.get(s.slider);
      setPlayerVolumePercent(37, video as unknown as HTMLVideoElement);
      expect(Number(slider.value)).toBe(37);
      expect(slider.events.at(-1)?.type).toBe('change');
      expect(getPlayerVolumePercent(video as unknown as HTMLVideoElement)).toBe(37);
      expect(video.volume).toBe(1);
    });

    test('track details without MediaSession or the player API', () => {
      const observer = Object.create(PlayerObserver.prototype);
      Object.assign(observer, { currentTrack: null, titleMismatch: null });
      expect(observer.extractTrackInfo()).toMatchObject({
        title: 'Never Gonna Give You Up',
        artist: 'Rick Astley',
        album: 'Whenever You Need Somebody',
        coverUrl: 'https://i.ytimg.com/vi/dQw4w9WgXcQ/bar.jpg',
        currentTimeSecs: 12,
        durationSecs: 214
      });
    });

    test('duration from the progress bar alone', () => {
      page.get(layout === 'old' ? '.time-info' : '.ytMusicMiniPlayerTimeInfo').remove();
      const observer = Object.create(PlayerObserver.prototype);
      Object.assign(observer, { currentTrack: null, titleMismatch: null });
      expect(observer.extractTrackInfo()?.durationSecs).toBe(214);
    });

    test('the player-bar tip finds its anchor', () => {
      expect(page.querySelector(TIP_STEPS[1].anchor)).toBe(page.get(s.bar));
    });

    test('the picture-in-picture button has a place in the bar', () => {
      const spot = pipMountPoint(document);
      expect(spot?.parent as unknown).toBe(page.get(s.pipParent));
      expect(spot?.before as unknown).toBe(layout === 'old' ? null : page.get('.ytMusicMiniPlayerMenuButton'));
    });

    test('a Listen Together guest’s clicks on the bar are caught', () => {
      const from = (selector: string) => {
        const button = page.get(selector);
        // The click lands on the icon inside the button.
        return guestControlFor((button.children[0] ?? button) as unknown as Element);
      };
      expect(from(s.next)).toBe('next');
      expect(from(s.previous)).toBe('previous');
      expect(from(s.playPause)).toBe('play_pause');
      expect(from(s.shuffle)).toBeNull();
      expect(from(s.mute)).toBeNull();
      expect(isNextButton(page.get(s.next) as unknown as Element)).toBe(true);
      expect(isNextButton(page.get(s.previous) as unknown as Element)).toBe(false);
    });

    test('themes style the bar', () => {
      for (const css of [AMBIENT_THEME_CSS, BASE_THEME_CSS]) {
        const rule = css.split('}').find((r) => r.includes('ytmusic-nav-bar'))!;
        expect(rule).toContain(s.bar);
      }
    });
  });
}
