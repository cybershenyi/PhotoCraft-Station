(() => {
  let activeMedia = null;
  const player = () => activeMedia || document.querySelector('audio,video');
  // The embed can play a detached Audio object. Its events never bubble to document.
  // The embedded player can reset volume on load, seek or track changes.
  // Retain the current fade level even for detached Audio instances.
  const levels = new WeakMap();
  const setLevel = (media, level) => {
    if (!levels.has(media)) {
      media.addEventListener('volumechange', () => {
        const wanted = levels.get(media);
        if (media === activeMedia && Math.abs(media.volume - wanted) > 0.0001)
          media.volume = wanted;
      });
    }
    levels.set(media, level);
    media.volume = level;
  };
  const nativePlay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function(...args) {
    if (activeMedia !== this) window.clearInterval(window.patchyVolumeTimer);
    activeMedia = this;
    setLevel(this, window.patchyGain);
    return nativePlay.apply(this, args);
  };
  const tracks = () => [...document.querySelectorAll('#song-list [data-action=playByIndex], #list-box [data-action=playByIndex]')]
    .filter(row => !row.matches('[disabled],[aria-disabled=true],.js-dis,.disabled,.z-dis') &&
      !row.querySelector('.icon-vip,.u-icn-vip,[data-vip="1"],[data-trial="1"]') &&
      ![row.title,...Array.from(row.querySelectorAll('[title]'),e=>e.title)]
        .some(t=>/仅限会员|VIP专享|仅试听|地区限制|not available in your region/i.test(t)));
  const current = rows => rows.findIndex(row => row.matches('.z-sel,.active,.selected') ||
                                                row.closest('.z-sel,.active,.selected'));
  window.patchyFade = (volume, pause = false, duration = 420) => {
    const media = player();
    if (!media) return;
    window.clearInterval(window.patchyVolumeTimer);
    const from = media.volume, start = performance.now();
    window.patchyVolumeTimer = window.setInterval(() => {
      const t = Math.min(1, (performance.now()-start)/duration);
      setLevel(media, from + (volume-from)*(.5-.5*Math.cos(Math.PI*t)));
      if (t === 1) { window.clearInterval(window.patchyVolumeTimer); if (pause) media.pause(); }
    }, 16);
  };
  const finishing = new WeakSet();
  document.addEventListener('play', event => {
    if (!(event.target instanceof HTMLMediaElement)) return;
    finishing.delete(event.target);
    activeMedia = event.target;
    setLevel(activeMedia, 0);
    window.patchyFade(window.patchyGain);
  }, true);
  document.addEventListener('timeupdate', event => {
    const media = event.target;
    if (!(media instanceof HTMLMediaElement) || media.paused) return;
    const remaining = (media.duration - media.currentTime) / media.playbackRate;
    if (remaining > 0 && remaining <= .65 && !finishing.has(media) && media.volume > 0) {
      finishing.add(media);
      window.patchyFade(0, false, Math.max(16, remaining * 1000));
    }
  }, true);
  document.addEventListener('seeked', event => {
    const media = event.target;
    if (media instanceof HTMLMediaElement && finishing.has(media) && media.duration - media.currentTime > 1) {
      finishing.delete(media);
      if (!media.paused) window.patchyFade(window.patchyGain);
    }
  }, true);
  const playbackTimeout = 30000;
  let waiting = 0;
  let failed = 0;
  const cancelWait = () => {
    window.clearTimeout(waiting);
    waiting = 0;
  };
  const selectTrack = (index, manual = false) => {
    cancelWait();
    if (manual) failed = 0;
    const rows = tracks();
    if (!rows[index]) return false;
    waiting = window.setTimeout(() => {
      waiting = 0;
      const media = player();
      if (!media || (!media.ended && media.currentTime > 0.1)) {
        failed = 0;
        return;
      }
      const available = tracks().length;
      if (++failed >= available) return;
      const next = index + 1;
      if (next < available) selectTrack(next);
      else if (window.patchyMode === 'repeat' || window.patchyMode === 'shuffle') selectTrack(0);
    }, playbackTimeout);
    rows[index].click();
    return true;
  };
  window.patchyCancelTrackWait = cancelWait;
  document.addEventListener('timeupdate', event => {
    if (waiting && event.target instanceof HTMLMediaElement && !event.target.paused && event.target.currentTime > 0.1) {
      cancelWait();
      failed = 0;
    }
  }, true);
  document.addEventListener('playing', event => {
    if (!(event.target instanceof HTMLMediaElement)) return;
    cancelWait();
    failed = 0;
  }, true);
  document.addEventListener('ended', event => {
    if (!(event.target instanceof HTMLMediaElement)) return;
    const rows = tracks(), now = current(rows), mode = window.patchyMode;
    if (now < 0 || !rows.length) return;
    event.stopImmediatePropagation();
    if (mode === 'one' || rows.length === 1) {
      event.target.currentTime = 0;
      event.target.play().catch(() => selectTrack(now + 1));
    } else if (mode === 'shuffle' && rows.length > 1) {
      selectTrack((now + 1 + Math.floor(Math.random() * (rows.length - 1))) % rows.length);
    } else if (now + 1 < rows.length) {
      selectTrack(now + 1);
    } else if (mode === 'repeat') {
      selectTrack(0);
    }
  }, true);
  window.stationPlay = play => {
    const media = player();
    if (play) {
      if (media) media.play().catch(() => {});
      else window.patchyStartUnplayed();
    } else {
      cancelWait();
      media?.pause();
    }
  };
  window.patchyRadioState = () => {
    const media = player();
    const duration = media && Number.isFinite(media.duration) ? media.duration : 0;
    return {seconds:media?.currentTime || 0, duration, track:window.patchyResume ? -1 : current(tracks()),
            playing:!!waiting || !!(media && !media.paused && !media.ended),
            seekable:duration > 0 && media.seekable.length > 0};
  };
  window.patchyRadioSeek = seconds => {
    const media = player();
    if (!media || !Number.isFinite(media.duration)) return false;
    const time = Math.max(0, Math.min(media.duration, seconds));
    for (let i = 0; i < media.seekable.length; ++i) {
      if (time >= media.seekable.start(i) && time <= media.seekable.end(i)) {
        media.currentTime = time;
        return true;
      }
    }
    return false;
  };
  window.patchyRadioVolume = value => {
    window.patchyGain = Math.min(1, Math.max(0, value));
    const media = player();
    if (!media || finishing.has(media)) return;
    // UI tracking must not depend on timers in a hidden WebView.
    window.clearInterval(window.patchyVolumeTimer);
    activeMedia = media;
    setLevel(media, window.patchyGain);
  };
  window.patchyRadioTracks = () => {
    const rows = tracks();
    const name = row => {
      const node = row.querySelector('.song-name,.name') || row;
      const text = node.textContent.trim().replace(/\s+/g, ' ');
      const full = (node.title || node.querySelector('[title]')?.title || row.title || '').trim();
      return full.length > text.length && full.startsWith(text.replace(/(…|\.{3})$/, '').trim()) ? full : text;
    };
    return {names:rows.map(name),
            current:current(rows)};
  };
  const resume = () => {
    const saved = window.patchyResume;
    if (!saved || !tracks()[saved.track]) return false;
    delete window.patchyResume;
    const seekSaved = () => {
      if (current(tracks()) === saved.track && window.patchyRadioSeek(saved.seconds)) return;
      if (++tries < 30) retry = setTimeout(seekSaved, 200);
    };
    let tries = 0, retry;
    const cancel = () => clearTimeout(retry);
    window.patchyCancelResume?.();
    window.patchyCancelResume = cancel;
    if (!selectTrack(saved.track, true)) return false;
    retry = setTimeout(seekSaved, 150);
    return true;
  };
  window.patchyRadioTrack = index => {
    delete window.patchyResume;
    window.patchyCancelResume?.();
    return selectTrack(index, true);
  };
  window.patchyStartUnplayed = () => {
    if (resume()) return true;
    if (player()?.currentTime > 0.1) return false;
    return selectTrack(Math.max(0, current(tracks())), true);
  };
  window.patchyRadioStep = step => {
    delete window.patchyResume;
    window.patchyCancelResume?.();
    const rows = tracks();
    const now = current(rows);
    if (!rows.length) return false;
    return selectTrack(now < 0 ? 0 : (now + step + rows.length) % rows.length, true);
  };
  // WebKit routes keyboard and headset transport controls to the active
  // media session even when the embedded player does not have keyboard focus.
  if (navigator.mediaSession) {
    for (const [action, step] of [['previoustrack', -1], ['nexttrack', 1]]) {
      try {
        navigator.mediaSession.setActionHandler(action, () => {
          if (!window.patchyRadioStep(step)) {
            const button = step > 0 ? 'next' : 'prev';
            document.querySelector('#player [data-action=' + button + ']')?.click();
          }
        });
      } catch { /* Older engines may support only play and pause. */ }
    }
  }
})();
