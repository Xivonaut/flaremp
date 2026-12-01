/* Finite camera moves over the approved, locally served photographic stills. */
(() => {
  'use strict';

  // Coordinates use the complete 1672 × 941 source plate. Exposure values
  // give relative light to the two real subjects identified in scene-motion.css.
  const shot = (at, x, y, zoom, first = 0, second = 0, road = 0) =>
    ({at, x, y, zoom, first, second, road});
  const take = (duration, ...frames) => ({duration, frames});
  const takes = {
    mesh: {
      a: take(1350, shot(0, 47, 58, 1.26), shot(.56, 38, 63, 1.68, .55), shot(1, 31, 63, 1.85, 1)),
      prepare: take(1850, shot(0, 31, 63, 1.85, 1), shot(.48, 36, 64, 1.85, 1, 0, .6), shot(.84, 40.5, 64, 1.92, 1, 0, 1), shot(1, 40.5, 64, 1.92, 1, 0, .55)),
      blocked: take(2200, shot(0, 33, 63, 1.78, 1), shot(.43, 42, 64, 2.03, 1, 0, 1), shot(.54, 42, 64, 2.03, 1, 0, .8), shot(.81, 37, 64, 1.92, .85, 0, .65), shot(1, 35, 63, 1.78, 1)),
      b: take(2280, shot(0, 32, 63, 1.84, 1), shot(.35, 40, 64, 1.94, 1, 0, .8), shot(.52, 45, 64, 1.91, .42, .45, 1), shot(.8, 53, 64, 1.79, 0, 1, .6), shot(1, 58, 62, 1.72, 0, 1))
    },
    streaming: {
      'downtown-near': take(1200, shot(0, 48, 51, 1.12), shot(1, 47, 54, 2.04, 1)),
      'downtown-wide': take(1350, shot(0, 47, 54, 2.04, 1), shot(.65, 48, 52, 1.43, .46), shot(1, 49, 51, 1.14, .2)),
      'west-near': take(1430, shot(0, 38, 48, 1.44), shot(.6, 28, 41, 1.88, 0, .68), shot(1, 22, 38, 2.26, 0, 1)),
      'west-wide': take(1350, shot(0, 22, 38, 2.26, 0, 1), shot(.64, 31, 43, 1.68, 0, .48), shot(1, 36, 46, 1.43, 0, .17))
    },
    sync: {
      predict: take(1150, shot(0, 30, 59, 1.74, .85), shot(.55, 37, 54, 1.66, .7), shot(1, 48, 51, 1.64, .1, .4)),
      reconcile: take(1520, shot(0, 31, 60, 1.75, .85), shot(.47, 51, 50, 1.65, 0, .42), shot(.59, 51, 50, 1.65, 0, .42), shot(.80, 38, 56, 1.81, .7), shot(1, 37, 56, 1.82, .9)),
      smooth: take(1570, shot(0, 49, 52, 1.69, .1), shot(.43, 41, 55, 1.74, .55), shot(.71, 38.5, 55.8, 1.76, .75), shot(1, 38, 56, 1.77, .85)),
      interpolate: take(1950, shot(0, 37, 53, 1.64), shot(.5, 53, 50, 1.7, 0, .54), shot(1, 66, 49, 1.78, 0, 1)),
      hold: take(1450, shot(0, 34, 60, 1.72, .6), shot(.35, 31, 61, 1.83, .95), shot(1, 31, 61, 1.83, .95))
    },
    world: {
      a: take(1340, shot(0, 48, 50, 1.05), shot(.64, 32, 59, 1.54, .62), shot(1, 23, 64, 2.20, .95)),
      b: take(1640, shot(0, 32, 58, 1.6, .75), shot(.41, 50, 55, 1.20), shot(.72, 66, 57, 1.52, 0, .5), shot(1, 77, 61, 2.18, 0, 1)),
      planned: take(1420, shot(0, 73, 61, 1.92, 0, .7), shot(.54, 58, 62, 1.5, 0, .15), shot(1, 49, 67, 1.55))
    },
    sdk: {
      preflight: take(1320, shot(0, 52, 53, 1.13), shot(.65, 67, 44, 1.7, 0, .58), shot(1, 74, 42, 2.04, 0, .85)),
      lifecycle: take(1600, shot(0, 74, 42, 2.04, 0, .85), shot(.53, 54, 42, 1.6, .28, .4), shot(1, 38, 42, 1.93, .95)),
      runtime: take(1400, shot(0, 38, 42, 1.93, .8), shot(.57, 45, 49, 1.43, .24), shot(1, 51, 55, 1.08))
    }
  };

  const defaultStates = {mesh:'a', streaming:'downtown-near', sync:'predict', world:'a', sdk:'preflight'};
  const mounted = new Map();
  const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)');
  const connection = window.navigator?.connection;
  const quiet = () => document.hidden || reduced?.matches || connection?.saveData ||
    document.documentElement.classList.contains('pause-motion') ||
    document.documentElement.classList.contains('quiet-motion');

  function transform({x, y, zoom}) {
    // Clamp the translation rather than exposing the unpainted edge of a shot.
    const move = focus => Math.min(0, Math.max((1 - zoom) * 100, 50 - zoom * focus));
    return 'translate(' + move(x) + '%, ' + move(y) + '%) scale(' + zoom + ')';
  }

  function exposure(camera, photo, road = false) {
    const layer = document.createElement('span');
    layer.className = road ? 'scene-motion-road' : 'scene-motion-exposure';
    layer.setAttribute('aria-hidden', 'true');
    const copy = document.createElement('img');
    copy.alt = '';
    copy.decoding = 'async';
    copy.loading = photo.loading || 'lazy';
    copy.src = photo.currentSrc || photo.src;
    layer.append(copy);
    camera.append(layer);
    return layer;
  }

  function stop(scene) {
    for (const animation of scene.animations) animation.cancel();
    scene.animations.length = 0;
    scene.frame.dataset.sceneMotion = 'still';
  }
  function settle() {
    for (const scene of mounted.values()) stop(scene);
  }

  const observer = 'IntersectionObserver' in window ? new IntersectionObserver(entries => {
    for (const entry of entries) {
      if (!entry.isIntersecting && mounted.has(entry.target)) stop(mounted.get(entry.target));
    }
  }) : null;

  function mount(frame, kind) {
    const existing = mounted.get(frame);
    if (existing) return existing.kind === kind ? existing : null;
    const photo = frame.querySelector('img');
    if (!photo) return null;
    const camera = document.createElement('div');
    camera.className = 'scene-motion-camera';
    photo.replaceWith(camera);
    camera.append(photo);
    const first = exposure(camera, photo);
    const second = exposure(camera, photo);
    const road = kind === 'mesh' ? exposure(camera, photo, true) : null;
    const scene = {frame, kind, camera, first, second, road, animations:[]};
    frame.dataset.sceneKind = kind;
    mounted.set(frame, scene);
    observer?.observe(frame);
    return scene;
  }

  const ease = 'cubic-bezier(.36,0,.24,1)';
  function run(node, key, values, duration, easing = 'linear') {
    // End state is committed before the animation; cancellation also lands there.
    node.style[key] = values[values.length - 1][key];
    return node.animate(values, {duration, easing});
  }
  function setFrame(scene, f) {
    scene.camera.style.transform = transform(f);
    scene.first.style.opacity = f.first;
    scene.second.style.opacity = f.second;
    if (scene.road) {
      scene.road.style.opacity = f.road;
      scene.road.firstElementChild.style.maskPosition = ((f.x - 7.5) / .85) + '% 50%';
    }
  }

  function show(frame, kind, state, {animate = true} = {}) {
    if (!frame || !Object.hasOwn(takes, kind)) return;
    let key = state;
    if (kind === 'streaming') {
      key = (state?.position === 'west' ? 'west' : 'downtown') + '-' +
        (state?.range === 'wide' ? 'wide' : 'near');
    }
    if (!Object.hasOwn(takes[kind], key)) key = defaultStates[kind];
    const scene = mount(frame, kind);
    if (!scene) return;
    const {duration, frames} = takes[kind][key];
    stop(scene);
    frame.dataset.sceneState = key;
    if (kind === 'mesh') frame.dataset.sceneOwner = key === 'b' ? 'b' : 'a';
    setFrame(scene, frames[frames.length - 1]);
    if (!animate || quiet() || !observer || !scene.camera.animate) return;
    const box = frame.getBoundingClientRect();
    if (!box.width || !box.height || box.bottom <= 0 || box.top >= window.innerHeight ||
        box.right <= 0 || box.left >= window.innerWidth) return;

    const keys = (property, value) => frames.map(f => ({offset:f.at, [property]:value(f)}));
    const cameraAnimation = run(scene.camera, 'transform', keys('transform', transform), duration, ease);
    const animations = scene.animations;
    animations.push(cameraAnimation,
      run(scene.first, 'opacity', keys('opacity', f => f.first), duration, ease),
      run(scene.second, 'opacity', keys('opacity', f => f.second), duration, ease));
    if (scene.road) {
      animations.push(run(scene.road, 'opacity', keys('opacity', f => f.road), duration, ease),
        run(scene.road.firstElementChild, 'maskPosition',
          keys('maskPosition', f => ((f.x - 7.5) / .85) + '% 50%'), duration, ease));
    }
    frame.dataset.sceneMotion = 'playing';
    cameraAnimation.onfinish = () => {
      if (scene.animations[0] === cameraAnimation) stop(scene);
    };
  }

  const settleWhenQuiet = () => { if (quiet()) settle(); };
  document.addEventListener('visibilitychange', settleWhenQuiet);
  window.addEventListener('pagehide', settle);
  reduced?.addEventListener?.('change', settleWhenQuiet);
  connection?.addEventListener?.('change', settleWhenQuiet);
  window.FlareSceneMotion = Object.freeze({show, settle});
})();
