/**
 * YouTube Music's player bar, which comes in two layouts picked per visitor:
 * `ytmusic-player-bar`, and `ytmusic-miniplayer` with its transport in
 * `ytmusic-wiz-player-controls`. Each selector here matches either, so only one
 * of its two halves is ever in a page. Never match on `aria-label` or `title`:
 * they are translated.
 */
const either = (old: string, current: string) => `${old}, ${current}`;

export const PLAYER_BAR = either('ytmusic-player-bar', 'ytmusic-miniplayer');

const CONTROLS = 'ytmusic-wiz-player-controls';
export const NEXT_BUTTON = either('ytmusic-player-bar .next-button', `${CONTROLS} .ytmusicPlayerControlsNextButton button`);
export const PREVIOUS_BUTTON = either('ytmusic-player-bar .previous-button', `${CONTROLS} .ytmusicPlayerControlsPreviousButton button`);
export const PLAY_PAUSE_BUTTON = either('ytmusic-player-bar #play-pause-button', `${CONTROLS} .ytmusicPlayerControlsPlayPauseButton button`);
export const SHUFFLE_BUTTON = either('ytmusic-player-bar .shuffle', `${CONTROLS} .ytmusicPlayerControlsShuffleButton button`);
export const REPEAT_BUTTON = either('ytmusic-player-bar .repeat', `${CONTROLS} .ytmusicPlayerControlsRepeatButton button`);

export const LIKE_BUTTON = either(
  'ytmusic-player-bar ytmusic-like-button-renderer #button-shape-like button',
  'ytmusic-miniplayer like-button-view-model button'
);
export const DISLIKE_BUTTON = either(
  'ytmusic-player-bar ytmusic-like-button-renderer #button-shape-dislike button',
  'ytmusic-miniplayer dislike-button-view-model button'
);

export const VOLUME_SLIDER = either('ytmusic-player-bar #volume-slider', 'ytmusic-miniplayer .ytMusicMiniPlayerVolumeWrapper input');
/** The new bar's mute button. The old bar's is found next to its slider. */
export const MINIPLAYER_MUTE_BUTTON = 'ytmusic-miniplayer .ytMusicMiniPlayerMuteButton button';

export const TITLE = either('ytmusic-player-bar .title', 'ytmusic-miniplayer .ytmusicTrackInfoTitle');
export const BYLINE = either('ytmusic-player-bar .byline', 'ytmusic-miniplayer .ytmusicTrackInfoBylineItem');
export const ARTWORK = either('ytmusic-player-bar .image, ytmusic-player-bar img#img', 'ytmusic-miniplayer img.ytmusicTrackInfoThumbnail');
export const TIME_INFO = either('ytmusic-player-bar .time-info, ytmusic-player-bar #time-info', 'ytmusic-miniplayer .ytMusicMiniPlayerTimeInfo');
export const PROGRESS_BAR = either('ytmusic-player-bar #progress-bar', 'ytmusic-miniplayer .ytMusicMiniPlayerProgressBar');

type QueueElement = Element & {
  queue?: { store?: { store?: { getState?: () => { queue?: { repeatMode?: string } } | undefined } } };
};

/** `'NONE'`, `'ALL'` or `'ONE'`. The old bar carries it as an attribute; the
 * new one only marks its button "pressed", so the queue's store is asked. */
export function repeatModeOfPage(): string | undefined {
  return (
    document.querySelector('ytmusic-player-bar')?.getAttribute('repeat-mode') ??
    document.querySelector<QueueElement>('ytmusic-player-queue')?.queue?.store?.store?.getState?.()?.queue?.repeatMode
  );
}
