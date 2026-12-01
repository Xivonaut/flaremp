/* The fixed-camera harbor crossing is rendered from the project's articulated plaza character. */
(() => {
  'use strict';
  const mounted = new WeakMap();
  const scriptURL = document.currentScript?.src;
  const assetURL = name => scriptURL ? new URL(name, scriptURL).href : './object-motion/' + name;
  const filenames = {
    clip: 'plaza-walk.mp4', start: 'plaza-start.webp', end: 'plaza-arrival.webp', empty: 'plaza-quiet.webp'
  };
  const posterFor = { a: 'start', b: 'end', planned: 'empty' };

  function mount(frame, options = {}) {
    if (!frame) return null;
    if (mounted.has(frame)) return mounted.get(frame);
    const urls = Object.fromEntries(Object.entries(filenames).map(([key, name]) => [key, options[key] || assetURL(name)]));
    const layer = document.createElement('div');
    layer.className = 'object-motion-film';
    layer.setAttribute('aria-hidden', 'true');
    const quietQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
    const network = window.navigator?.connection;
    const quiet = () => document.hidden || quietQuery.matches || network?.saveData ||
      document.documentElement.classList.contains('pause-motion') || document.documentElement.classList.contains('quiet-motion');
    const visible = () => {
      const box = frame.getBoundingClientRect();
      return !frame.closest?.('[hidden]') && box.width && box.height && box.bottom > 0 && box.top < window.innerHeight && box.right > 0 && box.left < window.innerWidth;
    };
    let state = Object.hasOwn(posterFor, options.initial) ? options.initial : 'a';
    let generation = 0;
    let destroyed = false;
    let shownPoster;
    let video;
    const loadedPosters = new Map();
    let finishReady;
    const ready = new Promise(resolve => { finishReady = resolve; });

    function setGeometry(element) {
      element.style.cssText = 'position:absolute;inset:0;display:block;width:100%;height:100%;object-fit:cover;pointer-events:none';
    }
    function getPoster(which) {
      if (!loadedPosters.has(which)) {
        const image = new Image();
        image.alt = '';
        image.decoding = 'async';
        setGeometry(image);
        const loaded = new Promise((resolve, reject) => {
          image.onload = () => resolve(image);
          image.onerror = reject;
        }).catch(error => { loadedPosters.delete(which); throw error; });
        loadedPosters.set(which, loaded);
        image.src = urls[which];
      }
      return loadedPosters.get(which);
    }
    function showPoster(which, version) {
      return getPoster(which).then(image => {
        if (destroyed) return;
        finishReady(true);
        if (generation !== version) return;
        if (shownPoster !== image) {
          shownPoster?.remove();
          // An already-playing video is always above its loading/endpoint still.
          if (video) layer.insertBefore(image, video);
          else layer.append(image);
          shownPoster = image;
        }
      }).catch(() => {
        if (destroyed) return;
        finishReady(false);
        if (generation !== version) return;
        shownPoster?.remove();
        shownPoster = null;
      });
    }
    function stopVideo() {
      if (!video) return;
      const previous = video;
      video = null;
      previous.onplaying = previous.onended = previous.onerror = previous.ontimeupdate = null;
      previous.pause();
      previous.removeAttribute('src');
      previous.load();
      previous.remove();
    }
    function markStill() {
      frame.dataset.objectMotion = 'still';
      frame.dataset.objectState = state;
      frame.dataset.objectPosition = state === 'b' ? '1.000' : '0.000';
      frame.dataset.objectVisible = String(state !== 'planned');
    }
    function settle() {
      if (destroyed) return;
      const version = ++generation;
      stopVideo();
      markStill();
      if (visible()) showPoster(posterFor[state], version);
    }
    function play(next = state, animate = true) {
      if (destroyed || !Object.hasOwn(posterFor, next)) return;
      state = next;
      if (next !== 'b' || !animate || quiet() || !visible()) { settle(); return; }
      const version = ++generation;
      stopVideo();
      markStill();
      frame.dataset.objectPosition = '0.000';
      const player = document.createElement('video');
      video = player;
      player.muted = true;
      player.playsInline = true;
      player.preload = 'none';
      player.disablePictureInPicture = true;
      setGeometry(player);
      player.style.visibility = 'hidden';
      layer.append(player);
      showPoster('start', version);
      player.onplaying = () => {
        if (generation !== version) return;
        if (quiet() || !visible()) { settle(); return; }
        player.style.visibility = 'visible';
        frame.dataset.objectMotion = 'playing';
      };
      player.ontimeupdate = () => {
        if (generation !== version || !Number.isFinite(player.currentTime)) return;
        frame.dataset.objectPosition = Math.min(1, player.currentTime / 6.695).toFixed(3);
      };
      const finish = () => { if (!destroyed && generation === version) settle(); };
      player.onended = player.onerror = finish;
      player.src = urls.clip;
      const pending = player.play();
      pending?.catch(finish);
    }
    const refresh = () => {
      if (quiet() || !visible() || !video) settle();
    };
    const observer = 'IntersectionObserver' in window ? new IntersectionObserver(refresh) : null;
    observer?.observe(frame);
    document.addEventListener('visibilitychange', refresh);
    quietQuery.addEventListener?.('change', refresh);
    network?.addEventListener?.('change', refresh);
    const controller = {
      ready, play, settle,
      destroy() {
        if (destroyed) return;
        destroyed = true;
        ++generation;
        stopVideo();
        observer?.disconnect();
        document.removeEventListener('visibilitychange', refresh);
        quietQuery.removeEventListener?.('change', refresh);
        network?.removeEventListener?.('change', refresh);
        loadedPosters.clear();
        layer.remove();
        mounted.delete(frame);
        finishReady(false);
      }
    };
    mounted.set(frame, controller);
    frame.append(layer);
    settle();
    return controller;
  }
  window.FlarePeopleMotion = Object.freeze({ mount });
})();
