/* A locked-off plate, original photographed car and a short practical road move. */
(() => {
  'use strict';
  const moduleUrl = document.currentScript?.src;
  const sourceUrl = moduleUrl ? new URL('../urban-street-v2.webp', moduleUrl).href : './urban-street-v2.webp';
  const patchUrl = moduleUrl ? new URL('coupe-clean-patch.webp', moduleUrl).href : './object-motion/coupe-clean-patch.webp';
  const width = 1672, height = 941;
  const crop = {x:855, y:343, w:455, h:193};
  // Rotoscope coordinates in a double-size inspection of the crop above.
  const contour = new Path2D(
    'M49 222 Q49 204 58 190 L59 178 Q68 163 82 153 Q96 145 121 141 ' +
    'L189 133 L202 133 Q199 119 207 113 Q217 108 231 111 L234 116 ' +
    'Q267 81 301 64 Q341 48 386 48 Q445 44 492 50 L543 54 ' +
    'L550 44 L558 46 L564 57 Q636 61 683 82 Q717 98 754 114 ' +
    'Q813 120 840 127 Q854 130 855 145 L859 173 Q875 186 878 198 ' +
    'L875 214 L873 245 L869 263 L867 281 Q863 292 851 294 L818 302 ' +
    'Q803 339 784 344 Q763 350 728 347 Q704 344 692 318 L530 318 ' +
    'Q521 342 506 348 Q486 354 454 348 Q424 346 410 325 L401 312 ' +
    'L342 312 L337 306 L169 293 Q160 310 149 312 L115 314 ' +
    'Q91 312 77 299 L67 282 L53 277 Q49 264 50 245 Z');
  const wheelFront = {x: 103, y: 244, rx: 30, ry: 51, lean: -.05};
  const wheelRear = {x: 444, y: 264, rx: 40, ry: 61, lean: -.07};
  const passingCar = [[0,-.32],[.27,-.06],[.55,.34],[.78,.65],[1,.90]];
  const motions = {
    a:{duration:2300, stops:[[0,-.32],[.56,-.11],[1,0]]},
    prepare:{duration:2850, stops:[[0,0],[.35,.17],[.72,.39],[1,.46]]},
    blocked:{duration:3950, stops:[[0,.08],[.38,.42],[.53,.47],[.70,.47],[1,.36]]},
    b:{duration:3550, stops:[[0,.02],[.20,.12],[.5,.43],[.8,.82],[1,1]]},
    predict:{duration:2700, stops:[[0,-.25],[.16,-.25],[.40,.01],[.73,.47],[1,.74]]},
    // The correction lands within two display frames at 60 Hz. This is a
    // change of the represented location, not the vehicle reversing physically.
    reconcile:{duration:3100, stops:[[0,-.17],[.36,.29],[.57,.70],[.64,.70],[.651,.27],[.77,.27],[1,.34]]},
    smooth:{duration:3250, stops:[[0,-.13],[.35,.39],[.48,.57],[.60,.53],[.77,.493],[.92,.481],[1,.48]]},
    interpolate:{duration:3100, stops:[[0,-.23],[.16,-.10],[.38,.14],[.62,.40],[.84,.64],[1,.78]]},
    hold:{duration:3050, stops:[[0,-.18],[.16,-.04],[.32,.19],[.48,.25],[1,.25]]},
    near:{duration:3650, stops:passingCar},
    wide:{duration:3650, stops:passingCar}
  };
  const controllers = new WeakMap();
  const makeCanvas = (w,h) => {
    const canvas = document.createElement('canvas');
    canvas.width=w; canvas.height=h;
    return canvas;
  };
  const loadImage = url => new Promise((resolve,reject) => {
    const img = new Image();
    img.onload=()=>resolve(img);
    img.onerror=()=>reject(new Error('Could not load the street plate'));
    img.src=url;
  });

  function prepare(original, patch) {
    // Replace only the occluded intersection and the old shadow. All other
    // building edges, people, reflections and distant traffic are source pixels.
    const background=makeCanvas(width,height);
    const bg=background.getContext('2d');
    bg.drawImage(original,0,0);
    const repair=makeCanvas(892,244);
    const rc=repair.getContext('2d');
    rc.filter='blur(8px)';
    rc.fillStyle='black';rc.save();rc.translate(-460,-325);
    rc.beginPath();
    rc.moveTo(481,526);rc.lineTo(688,507);rc.lineTo(850,477);rc.lineTo(899,401);
    rc.lineTo(979,365);rc.lineTo(1040,344);rc.lineTo(1153,344);rc.lineTo(1232,371);
    rc.lineTo(1299,390);rc.lineTo(1320,434);rc.lineTo(1317,534);rc.lineTo(1167,544);
    rc.lineTo(940,548);rc.lineTo(692,542);rc.lineTo(485,545);rc.closePath();rc.fill();rc.restore();
    rc.filter='none';rc.globalCompositeOperation='source-in';rc.drawImage(patch,0,0);
    bg.drawImage(repair,460,325);

    const car=makeCanvas(crop.w*2,crop.h*2);
    const cc=car.getContext('2d');
    cc.clip(contour);
    cc.drawImage(original,crop.x,crop.y,crop.w,crop.h,0,0,car.width,car.height);
    // Recover the actual cast-shadow matte by comparing the locked-off street
    // and its reconstructed clean plate. This preserves the characteristic
    // long, grazing sunset shadow and the tyre contacts when the subject moves.
    const sx=468, sy=480, sw=860, sh=72;
    const shadow=makeCanvas(sw,sh), sc=shadow.getContext('2d',{willReadFrequently:true});
    const sample=source=>{
      sc.clearRect(0,0,sw,sh);
      sc.filter='blur(1.3px)';
      sc.drawImage(source,sx,sy,sw,sh,0,0,sw,sh);
      sc.filter='none';
      return sc.getImageData(0,0,sw,sh).data;
    };
    const bright=sample(background), dark=sample(original);
    const pixels=sc.createImageData(sw,sh);
    for(let y=0;y<sh;y++) for(let x=0;x<sw;x++) {
      const px=x+sx, py=y+sy, i=(y*sw+x)*4;
      const luminance=buffer=>buffer[i]*.2126+buffer[i+1]*.7152+buffer[i+2]*.0722;
      const lit=luminance(bright), shaded=luminance(dark);
      const left=Math.max(0,Math.min(1,(px-470)/290));
      const axis=534-19*left;
      const margin=(8+21*left)-Math.abs(py-axis);
      const feather=Math.max(0,Math.min(1,margin/5,(px-470)/26,(1325-px)/36));
      const alpha=Math.max(0,Math.min(.94,(lit-shaded-2)/Math.max(1,lit-10)));
      pixels.data[i]=13;pixels.data[i+1]=15;pixels.data[i+2]=20;
      pixels.data[i+3]=Math.round(255*alpha*feather);
    }
    sc.putImageData(pixels,0,0);
    return {background,car,shadow,shadowX:sx,shadowY:sy};
  }

  // Monotone cubic interpolation through hand-timed positions, with zero
  // slopes at holds and reversals so the car brakes before backing up.
  function positionAt(stops,t) {
    const slope=i=>{
      if(i===0 || i===stops.length-1) return 0;
      const before=(stops[i][1]-stops[i-1][1])/(stops[i][0]-stops[i-1][0]);
      const after=(stops[i+1][1]-stops[i][1])/(stops[i+1][0]-stops[i][0]);
      return before*after>0 ? 2*before*after/(before+after) : 0;
    };
    let i=0;
    while(i<stops.length-2 && t>stops[i+1][0]) i++;
    const [a,p]=stops[i], [b,q]=stops[i+1], d=b-a, u=Math.max(0,Math.min(1,(t-a)/d));
    const u2=u*u,u3=u2*u;
    return (2*u3-3*u2+1)*p+(u3-2*u2+u)*d*slope(i)+
      (-2*u3+3*u2)*q+(u3-u2)*d*slope(i+1);
  }

  function spinWheel(ctx,car,w,theta) {
    ctx.save();
    ctx.translate(w.x,w.y);ctx.rotate(w.lean);ctx.scale(w.rx,w.ry);
    ctx.beginPath();ctx.arc(0,0,1,0,Math.PI*2);ctx.clip();
    ctx.rotate(theta);
    ctx.drawImage(car,w.x-w.rx,w.y-w.ry,w.rx*2,w.ry*2,-1,-1,2,2);
    ctx.restore();
  }

  function shade(ctx,x,y,rx,ry,alpha,angle) {
    ctx.save();ctx.translate(x,y);ctx.rotate(angle);ctx.scale(rx,ry);
    const grad=ctx.createRadialGradient(0,0,0,0,0,1);
    grad.addColorStop(0,'rgba(22,18,18,'+alpha+')');
    grad.addColorStop(.62,'rgba(22,18,18,'+(alpha*.78)+')');
    grad.addColorStop(1,'rgba(22,18,18,0)');
    ctx.fillStyle=grad;ctx.fillRect(-1,-1,2,2);ctx.restore();
  }

  function visibility(key,p) {
    // At the edge of the near example, transition the entire vehicle and its
    // footprint together. The same distant pose remains visible in wide view.
    if(key!=='near') return 1;
    return Math.max(0, Math.min(1, (.48-p)/.045));
  }

  function paint(ctx,canvas,plates,key,t) {
    const p=positionAt(motions[key].stops,t);
    const scale=1-.27*p;
    ctx.setTransform(canvas.width/width,0,0,canvas.height/height,0,0);
    ctx.drawImage(plates.background,0,0);
    const opacity=visibility(key,p);
    if(!opacity) return p;
    ctx.save();
    ctx.globalAlpha=opacity;
    ctx.translate(1084-384*p,515-49*p);
    ctx.scale(scale,scale);
    ctx.translate(-1084,-515);
    // Late light from the right casts a shadow left along the road.
    ctx.drawImage(plates.shadow,plates.shadowX,plates.shadowY);
    shade(ctx,1038,506,186,7,.25,.06);
    shade(ctx,1082,517.6,32,3.8,.66,.01);
    shade(ctx,911,500.0,23,3.0,.62,.015);
    shade(ctx,1231,516.7,30,3.4,.63,-.02);
    ctx.translate(crop.x,crop.y);ctx.scale(.5,.5);
    ctx.drawImage(plates.car,0,0);
    // The projected circular rims are elliptical in this view. Rotate the
    // sampled original spokes in wheel space, preserving tyres and bodywork.
    const theta=-p*13.8;
    spinWheel(ctx,plates.car,wheelFront,theta);
    spinWheel(ctx,plates.car,wheelRear,theta);
    if((key==='blocked' && t>.37 && t<.79) || (key==='hold' && t>.32)) {
      ctx.save();
      const gain=key==='hold' ? Math.min(1,(t-.32)/.10) : Math.min(1,(t-.37)/.08,(.79-t)/.10);
      ctx.beginPath();ctx.rect(580,144,111,19);ctx.rect(808,151,46,16);ctx.clip();
      ctx.filter='brightness('+(1+.50*gain)+') saturate('+(1+.36*gain)+')';
      ctx.drawImage(plates.car,0,0);ctx.restore();
    }
    ctx.restore();
    return p;
  }

  // Three feature stages reuse these same immutable compositing plates.
  // Cache only one source pair, including while its first load is pending.
  let cached;
  function loadPlates(source, patch) {
    if(cached?.source===source && cached?.patch===patch) return cached.promise;
    const entry={source,patch};
    entry.promise=Promise.all([loadImage(source),loadImage(patch)])
      .then(([original,repair])=>prepare(original,repair))
      .catch(error=>{if(cached===entry) cached=undefined;throw error;});
    cached=entry;
    return entry.promise;
  }

  function mount(frame, options={}) {
    if(controllers.has(frame)) return controllers.get(frame);
    const canvas=makeCanvas(width,height);
    canvas.className='object-motion-film';
    canvas.setAttribute('aria-hidden','true');
    const ctx=canvas.getContext('2d',{alpha:false});
    if(!ctx) return null;
    const quietQuery=window.matchMedia('(prefers-reduced-motion: reduce)');
    const network=window.navigator.connection;
    const quiet=()=>document.hidden || quietQuery.matches || network?.saveData ||
      document.documentElement.classList.contains('pause-motion') ||
      document.documentElement.classList.contains('quiet-motion');
    let key=Object.hasOwn(motions,options.initial)?options.initial:'a';
    let plates, raf=0, destroyed=false, visible=true;
    const render=t=>{
      if(!plates) return;
      const position=paint(ctx,canvas,plates,key,t);
      frame.dataset.objectPosition=position.toFixed(3);
      frame.dataset.objectVisible=String(visibility(key,position)>0);
      frame.dataset.objectState=key;
    };
    function cancel() {
      cancelAnimationFrame(raf);raf=0;
    }
    function settle() {
      cancel();render(1);frame.dataset.objectMotion='still';
    }
    function inViewport() {
      const box=frame.getBoundingClientRect();
      return !!(box.width && box.height && box.bottom>0 && box.top<window.innerHeight &&
        box.right>0 && box.left<window.innerWidth);
    }
    function play(next=key, animate=true) {
      if(destroyed || !Object.hasOwn(motions,next)) return;
      key=next;cancel();
      if(!plates || !animate || quiet() || !inViewport()) {settle();return;}
      visible=true;
      const start=performance.now();
      frame.dataset.objectMotion='playing';render(0);
      function tick(now) {
        const t=Math.min(1,(now-start)/motions[key].duration);
        render(t);
        if(t<1 && visible && !quiet()) raf=requestAnimationFrame(tick);
        else settle();
      }
      raf=requestAnimationFrame(tick);
    }
    const observer='IntersectionObserver' in window ? new IntersectionObserver(entries=>{
      visible=entries[entries.length-1].isIntersecting;
      if(!visible) settle();
    }) : null;
    observer?.observe(frame);
    const onQuiet=()=>{if(quiet()) settle();};
    document.addEventListener('visibilitychange',onQuiet);
    quietQuery.addEventListener?.('change',onQuiet);
    network?.addEventListener?.('change',onQuiet);
    const ready=loadPlates(options.source || sourceUrl,options.patch || patchUrl)
      .then(prepared=>{
        if(destroyed) return false;
        plates=prepared;frame.append(canvas);settle();return true;
      }).catch(()=>false);
    const controller={
      ready,play,settle,
      seek(next,t) {
        if(!Object.hasOwn(motions,next) || !Number.isFinite(t)) return;
        cancel();key=next;render(Math.max(0,Math.min(1,t)));frame.dataset.objectMotion='still';
      },
      destroy() {
        destroyed=true;cancel();observer?.disconnect();
        document.removeEventListener('visibilitychange',onQuiet);
        quietQuery.removeEventListener?.('change',onQuiet);
        network?.removeEventListener?.('change',onQuiet);
        canvas.remove();controllers.delete(frame);
      }
    };
    controllers.set(frame,controller);return controller;
  }
  window.FlareObjectMotion=Object.freeze({mount});
})();
