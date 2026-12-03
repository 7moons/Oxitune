import { setPlayerVolumePercent } from './playerVolume';
import { takeRoomNext } from './syncRole';

/** The subset of YouTube's player API (`#movie_player`) Oxitune calls. */
export type MoviePlayer = HTMLElement & {
  getVideoData?: () => { video_id?: string } | undefined;
  getCurrentTime?: () => number;
  getDuration?: () => number;
  seekTo?: (seconds: number, allowSeekAhead?: boolean) => void;
  playVideo?: () => void;
  pauseVideo?: () => void;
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
    return document.querySelector('ytmusic-player-bar');
  }

  /** Play and pause go to the player, as YTM's own space key does, not to
   * its play button: after a Listen Together hand-over the button was seen
   * not to resume while the space key did. */
  static playPause(): void {
    const video = this.getVideo();
    if (!video) {
      document.querySelector<HTMLElement>('ytmusic-player-bar #play-pause-button')?.click();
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
    const nextBtn = document.querySelector<HTMLElement>(
      'ytmusic-player-bar .next-button, #player-bar-background .next-button, .next-button'
    );
    if (nextBtn) {
      nextBtn.click();
    }
  }

  static previous(): void {
    const prevBtn = document.querySelector<HTMLElement>(
      'ytmusic-player-bar .previous-button, #player-bar-background .previous-button, .previous-button'
    );
    if (prevBtn) {
      prevBtn.click();
    }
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
    // `#button-shape-like` works in every UI language; the aria-label
    // fallback only matched English.
    const likeBtn = document.querySelector<HTMLElement>(
      'ytmusic-player-bar ytmusic-like-button-renderer #button-shape-like button, ytmusic-player-bar #like-button-renderer #button[aria-label*="Like"], ytmusic-like-button-renderer #button[aria-label*="Like"]'
    );
    if (likeBtn) {
      likeBtn.click();
    }
  }

  static toggleDislike(): void {
    const dislikeBtn = document.querySelector<HTMLElement>(
      'ytmusic-player-bar ytmusic-like-button-renderer #button-shape-dislike button, ytmusic-player-bar #like-button-renderer #button[aria-label*="Dislike"], ytmusic-like-button-renderer #button[aria-label*="Dislike"]'
    );
    if (dislikeBtn) {
      dislikeBtn.click();
    }
  }

  /** YTM's own like state for the playing song (`like-status` on the
   * player bar's like renderer; read only). */
  static getLikeStatus(): 'like' | 'dislike' | 'none' {
    const status = document
      .querySelector('ytmusic-player-bar ytmusic-like-button-renderer')
      ?.getAttribute('like-status');
    return status === 'LIKE' ? 'like' : status === 'DISLIKE' ? 'dislike' : 'none';
  }

  static getRepeatMode(): 'none' | 'all' | 'one' {
    const mode = document.querySelector('ytmusic-player-bar')?.getAttribute('repeat-mode');
    return mode === 'ALL' ? 'all' : mode === 'ONE' ? 'one' : 'none';
  }

  static isShuffleOn(): boolean {
    return document.querySelector('ytmusic-player-bar')?.hasAttribute('shuffle-on') ?? false;
  }

  static toggleShuffle(): void {
    document.querySelector<HTMLElement>('ytmusic-player-bar .shuffle, ytmusic-player-bar #shuffle-button')?.click();
  }

  /** Off → all → one → off, like YTM's own button. */
  static cycleRepeat(): void {
    document.querySelector<HTMLElement>('ytmusic-player-bar .repeat, ytmusic-player-bar #repeat-button')?.click();
  }

  static toggleMute(): void {
    const volumeBtn = document.querySelector<HTMLElement>('ytmusic-player-bar #volume-slider');
    const video = this.getVideo();
    if (video) {
      video.muted = !video.muted;
    }
    if (volumeBtn) {
      const muteBtn = volumeBtn.parentElement?.querySelector<HTMLElement>('paper-icon-button, #button');
      if (muteBtn) muteBtn.click();
    }
  }
}
