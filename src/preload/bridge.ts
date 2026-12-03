import { setPlayerVolumePercent } from './playerVolume';
import { takeRoomNext } from './syncRole';
import * as bar from './playerBar';

/** The subset of YouTube's player API (`#movie_player`) Oxitune calls. */
export type MoviePlayer = HTMLElement & {
  getVideoData?: () => { video_id?: string } | undefined;
  getCurrentTime?: () => number;
  getDuration?: () => number;
  seekTo?: (seconds: number, allowSeekAhead?: boolean) => void;
  playVideo?: () => void;
  pauseVideo?: () => void;
  nextVideo?: () => void;
  previousVideo?: () => void;
  /** -1 unstarted, 0 ended, 1 playing, 2 paused, 3 buffering, 5 cued. */
  getPlayerState?: () => number;
  getPlayerResponse?: () =>
    | {
        playabilityStatus?: { status?: string; reason?: string };
        videoDetails?: { videoId?: string };
        playerConfig?: { audioConfig?: { loudnessDb?: number } };
        microformat?: { microformatDataRenderer?: { tags?: unknown } };
      }
    | undefined;
};

export class PlayerBridge {
  static getVideo(): HTMLVideoElement | null {
    return document.querySelector('video') || document.querySelector('.html5-main-video');
  }

  static getPlayerBar(): HTMLElement | null {
    return document.querySelector(bar.PLAYER_BAR);
  }

  /** Play and pause go to the player, as YTM's own space key does, not to
   * its play button: after a Listen Together hand-over the button was seen
   * not to resume while the space key did. */
  static playPause(): void {
    const video = this.getVideo();
    if (!video) {
      document.querySelector<HTMLElement>(bar.PLAY_PAUSE_BUTTON)?.click();
    } else if (video.paused) {
      this.play();
    } else {
      this.pause();
    }
  }

  static play(): void {
    const video = this.getVideo();
    if (!video?.paused) return;
    const player = this.getMoviePlayer();
    if (player?.playVideo) player.playVideo();
    else void video.play()?.catch((e: unknown) => console.warn('[Oxitune player] play failed:', e));
  }

  static pause(): void {
    const video = this.getVideo();
    if (!video || video.paused) return;
    const player = this.getMoviePlayer();
    if (player?.pauseVideo) player.pauseVideo();
    else video.pause();
  }

  /** Next song: the room's shared queue when this page hosts one that has
   * songs (see `takeRoomNext`), YTM's own up-next otherwise. */
  static next(): void {
    if (takeRoomNext()) return;
    this.nextInYtm();
  }

  /** YTM's own next button, whatever a room says. */
  static nextInYtm(): void {
    this.pressOrCall(bar.NEXT_BUTTON, 'nextVideo');
  }

  static previous(): void {
    this.pressOrCall(bar.PREVIOUS_BUTTON, 'previousVideo');
  }

  /** The bar's button, or the player itself while no bar is rendered. */
  private static pressOrCall(button: string, method: 'nextVideo' | 'previousVideo'): void {
    const el = document.querySelector<HTMLElement>(button);
    if (el) el.click();
    else this.getMoviePlayer()?.[method]?.();
  }

  /** YTM's player (`#movie_player`); only the calls typed here are used. */
  static getMoviePlayer(): MoviePlayer | null {
    return document.getElementById('movie_player') as MoviePlayer | null;
  }

  /** Seeks the loaded song, through YTM's player like its own progress bar
   * does. The video element's timeline is not the song's: YTM appends the
   * next song to the same media stream, so `video.currentTime = 13` could
   * land in the previous song, and YTM then jumped back to the start of
   * the current one (a Listen Together guest heard the old song at 0:00). */
  static seekTo(seconds: number): void {
    if (isNaN(seconds)) return;
    const player = this.getMoviePlayer();
    if (typeof player?.seekTo === 'function') {
      const duration = player.getDuration?.();
      const max = typeof duration === 'number' && duration > 0 ? duration : seconds;
      player.seekTo(Math.max(0, Math.min(seconds, max)), true);
      return;
    }
    const video = this.getVideo();
    if (video) {
      video.currentTime = Math.max(0, Math.min(seconds, video.duration || seconds));
    }
  }

  static setVolume(volume: number): void {
    const video = this.getVideo();
    if (video) {
      setPlayerVolumePercent(volume * 100, video);
    }
  }

  static toggleLike(): void {
    document.querySelector<HTMLElement>(bar.LIKE_BUTTON)?.click();
  }

  static toggleDislike(): void {
    document.querySelector<HTMLElement>(bar.DISLIKE_BUTTON)?.click();
  }

  /** YTM's own like state for the playing song (read only): `like-status`
   * on the old bar's like renderer, the pressed button on the new bar. */
  static getLikeStatus(): 'like' | 'dislike' | 'none' {
    const status = document
      .querySelector('ytmusic-player-bar ytmusic-like-button-renderer')
      ?.getAttribute('like-status');
    const pressed = (button: string) => document.querySelector(button)?.getAttribute('aria-pressed') === 'true';
    if (status === 'LIKE' || (!status && pressed(bar.LIKE_BUTTON))) return 'like';
    if (status === 'DISLIKE' || (!status && pressed(bar.DISLIKE_BUTTON))) return 'dislike';
    return 'none';
  }

  static getRepeatMode(): 'none' | 'all' | 'one' {
    const mode = bar.repeatModeOfPage();
    return mode === 'ALL' ? 'all' : mode === 'ONE' ? 'one' : 'none';
  }

  static isShuffleOn(): boolean {
    const old = document.querySelector('ytmusic-player-bar');
    if (old) return old.hasAttribute('shuffle-on');
    return document.querySelector(bar.SHUFFLE_BUTTON)?.getAttribute('aria-pressed') === 'true';
  }

  static toggleShuffle(): void {
    document.querySelector<HTMLElement>(bar.SHUFFLE_BUTTON)?.click();
  }

  /** Off → all → one → off, like YTM's own button. */
  static cycleRepeat(): void {
    document.querySelector<HTMLElement>(bar.REPEAT_BUTTON)?.click();
  }

  static toggleMute(): void {
    // The new bar's button mutes player and video together.
    const miniplayerMute = document.querySelector<HTMLElement>(bar.MINIPLAYER_MUTE_BUTTON);
    if (miniplayerMute) {
      miniplayerMute.click();
      return;
    }
    const slider = document.querySelector<HTMLElement>('ytmusic-player-bar #volume-slider');
    const video = this.getVideo();
    if (video) {
      video.muted = !video.muted;
    }
    slider?.parentElement?.querySelector<HTMLElement>('paper-icon-button, #button')?.click();
  }
}
