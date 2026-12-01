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
    // The rejected estimate is held until the correction arrives. This is a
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

  // Distances are positions along the same synthetic drive, measured in the
  // original street's perspective. The clock is shared by the two views.
  const comparisonView = {x:510,y:293,w:900,h:300};
  const fixedView = {x:0,y:0,w:width,h:height};
  const comparisons = {
    predict:{
      duration:4650, keyMoment:.48,
      client:[[0,.02],[.13,.14],[.33,.53],[.48,.78],[.60,.82],[1,.82]],
      server:[[0,.02],[.75,.82]],
      phases:[
        [0,'Input received','Moving on local input','Last accepted position','Your screen responds as soon as you steer.'],
        [.24,'Prediction leads','Estimated position','Still waiting','Your screen is ahead. The server has yet to confirm the move.'],
        [.75,'Confirmed','Estimate matched','Move accepted','The server confirms the estimate. Both views agree.']
      ]
    },
    reconcile:{
      duration:4900, keyMoment:.54,
      client:[[0,.03],[.22,.44],[.39,.94],[.64,.94],[.647,.31],[1,.31]],
      server:[[0,.03],[.41,.31]],
      phases:[
        [0,'Prediction','Estimating','Last accepted position','The client estimates how far the car travels.'],
        [.41,'Estimate rejected','Too far forward','Shorter move accepted','The server accepts a shorter move. Watch the client’s car.'],
        [.647,'Position reset','Snapped back','Accepted position','The client snaps back to the accepted spot in one frame.']
      ]
    },
    smooth:{
      duration:4950, keyMoment:.44,
      client:[[0,.03],[.22,.48],[.39,.76],[.50,.74],[.65,.645],[.80,.574],[.91,.558],[1,.555]],
      server:[[0,.03],[.23,.38],[.35,.555]],
      phases:[
        [0,'Moving','Local display','Receiving updates','Both views follow the same drive.'],
        [.35,'Small offset','Slightly ahead','Fixed position','The server holds its accepted spot. The client eases back toward it.'],
        [.90,'Offset settled','Settled in place','Same accepted spot','The small display offset disappears gradually.']
      ]
    },
    interpolate:{
      duration:4800, keyMoment:.48,
      client:[[0,.04],[.20,.04],[.34,.145],[.50,.305],[.66,.47],[.82,.645],[1,.83]],
      server:[[0,.04],[.20,.57],[.71,.96]],
      phases:[
        [0,'Snapshot A','Showing A','Snapshot A','The client starts with an accepted position.'],
        [.20,'Between A and B','Drawing between A and B','Snapshot B received','The server has supplied B. The client fills the space between A and B.'],
        [.71,'Between B and C','Drawing toward C','Snapshot C received','The server advances in steps. The car on your screen keeps moving.']
      ]
    },
    hold:{
      duration:4800, keyMoment:.58,
      client:[[0,.01],[.15,.095],[.27,.16],[1,.16]],
      server:[[0,.01],[.15,.095],[.27,.16],[.43,.83],[.63,.92],[.82,.99]],
      phases:[
        [0,'Updates arriving','Following updates','Position accepted','The client receives the beginning of the drive.'],
        [.27,'Delivery interrupted','Holding the last update','Still accepting moves','The next update never reaches the client. Its car stops.'],
        [.63,'Still waiting','Frozen at the same spot','Farther down the road','The server has moved on. The client still shows the last position it received.']
      ]
    }
  };

  function comparisonAt(key,t) {
    const take=comparisons[key];
    let accepted=take.server[0][1], phase=take.phases[0];
    for(const entry of take.server) if(t>=entry[0]) accepted=entry[1];
    for(const entry of take.phases) if(t>=entry[0]) phase=entry;
    const client=key==='reconcile' && t>=.64 && t<.647 ? .94 : positionAt(take.client,t);
    return {client,server:accepted,phase};
  }

  function buildComparison(jump) {
    const element = (tag, cls, label) => {
      const node=document.createElement(tag);node.className=cls;
      if(label) node.textContent=label;
      return node;
    };
    const root=element('div','movement-comparison');
    const panes=element('div','movement-comparison-panes');
    function makePane(title) {
      const figure=element('figure','movement-comparison-pane');
      const heading=element('figcaption','movement-comparison-label');
      const state=element('span','movement-comparison-state');
      heading.append(element('strong','movement-comparison-title',title),state);
      const canvas=makeCanvas(900,300);
      canvas.className='movement-comparison-picture';canvas.setAttribute('aria-hidden','true');
      const ctx=canvas.getContext('2d',{alpha:false});
      figure.append(heading,canvas);panes.append(figure);
      return {canvas,ctx,state};
    }
    const client=makePane('Client display'), server=makePane('Server accepted');
    if(!client.ctx || !server.ctx) return null;
    const line=element('p','movement-comparison-phase');
    line.setAttribute('role','status');
    const phaseName=element('strong','movement-phase-name');
    const detail=element('span','movement-phase-detail');
    line.append(phaseName,detail);
    const checkpoints=element('div','movement-comparison-checkpoints');
    checkpoints.setAttribute('role','group');checkpoints.setAttribute('aria-label','Inspect a moment in the example');
    const buttons=['Start','Key moment','Result'].map((label,i)=>{
      const button=element('button','movement-comparison-checkpoint',label);
      button.type='button';button.addEventListener('click',()=>jump(i));
      checkpoints.append(button);return button;
    });
    root.append(panes,line,checkpoints);
    let lastPhase;
    // In particular a held car reuses its last painted pixels. Both views are
    // registered to precisely the same fixed crop and use the original wheel art.
    function drawPane(pane,plates,position) {
      if(pane.position===position) return;
      drawPosition(pane.ctx,pane.canvas,plates,position,1,0,comparisonView);
      pane.position=position;
    }
    function draw(plates,key,t,checkpoint) {
      const sample=comparisonAt(key,t);
      drawPane(client,plates,sample.client);drawPane(server,plates,sample.server);
      if(lastPhase!==sample.phase) {
        const [,name,clientStatus,serverStatus,explanation]=sample.phase;
        client.state.textContent=clientStatus;server.state.textContent=serverStatus;
        phaseName.textContent=name;detail.textContent=explanation;lastPhase=sample.phase;
      }
      buttons.forEach((button,i)=>{
        const value=String(checkpoint===i);
        if(button.getAttribute('aria-pressed')!==value) button.setAttribute('aria-pressed',value);
      });
      return sample;
    }
    return {root,draw};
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
    const brake=key==='hold' && t>.32 ? Math.min(1,(t-.32)/.10) :
      key==='blocked' && t>.37 && t<.79 ? Math.min(1,(t-.37)/.08,(.79-t)/.10) : 0;
    drawPosition(ctx,canvas,plates,p,visibility(key,p),brake,fixedView);
    return p;
  }

  function drawPosition(ctx,canvas,plates,p,opacity,brake,view) {
    const scale=1-.27*p;
    const sx=canvas.width/view.w, sy=canvas.height/view.h;
    ctx.setTransform(sx,0,0,sy,-view.x*sx,-view.y*sy);
    ctx.drawImage(plates.background,view.x,view.y,view.w,view.h,view.x,view.y,view.w,view.h);
    if(!opacity) return;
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
    if(brake>0) {
      ctx.save();
      ctx.beginPath();ctx.rect(580,144,111,19);ctx.rect(808,151,46,16);ctx.clip();
      ctx.filter='brightness('+(1+.50*brake)+') saturate('+(1+.36*brake)+')';
      ctx.drawImage(plates.car,0,0);ctx.restore();
    }
    ctx.restore();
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
    const comparison=options.comparison ? buildComparison(checkpoint=>{
      const t=[0,comparisons[key].keyMoment,1][checkpoint];
      cancel();render(t,checkpoint);frame.dataset.objectMotion='still';
    }) : null;
    if(options.comparison && !comparison) return null;
    const allowed=comparison?comparisons:motions;
    const canvas=comparison?null:makeCanvas(width,height);
    if(canvas) {canvas.className='object-motion-film';canvas.setAttribute('aria-hidden','true');}
    const ctx=canvas?.getContext('2d',{alpha:false});
    if(!ctx && !comparison) return null;
    const quietQuery=window.matchMedia('(prefers-reduced-motion: reduce)');
    const network=window.navigator.connection;
    const quiet=()=>document.hidden || quietQuery.matches || network?.saveData ||
      document.documentElement.classList.contains('pause-motion') ||
      document.documentElement.classList.contains('quiet-motion');
    let key=Object.hasOwn(allowed,options.initial)?options.initial:comparison?'predict':'a';
    let plates, raf=0, destroyed=false, visible=true;
    const render=(t,checkpoint=null)=>{
      if(!plates) return;
      if(comparison) {
        const sample=comparison.draw(plates,key,t,checkpoint);
        frame.dataset.clientPosition=sample.client.toFixed(3);
        frame.dataset.serverPosition=sample.server.toFixed(3);
        frame.dataset.comparePhase=sample.phase[1];
        frame.dataset.objectPosition=frame.dataset.clientPosition;
        frame.dataset.objectVisible='true';
      } else {
        const position=paint(ctx,canvas,plates,key,t);
        frame.dataset.objectPosition=position.toFixed(3);
        frame.dataset.objectVisible=String(visibility(key,position)>0);
      }
      frame.dataset.objectState=key;
    };
    function cancel() {
      cancelAnimationFrame(raf);raf=0;
    }
    function settle() {
      cancel();render(comparison?comparisons[key].keyMoment:1,comparison?1:2);frame.dataset.objectMotion='still';
    }
    function inViewport() {
      const box=frame.getBoundingClientRect();
      return !!(box.width && box.height && box.bottom>0 && box.top<window.innerHeight &&
        box.right>0 && box.left<window.innerWidth);
    }
    function play(next=key, animate=true) {
      if(destroyed || !Object.hasOwn(allowed,next)) return;
      key=next;cancel();
      if(!plates || !animate || quiet() || !inViewport()) {settle();return;}
      visible=true;
      const start=performance.now();
      frame.dataset.objectMotion='playing';render(0);
      function tick(now) {
        if(!visible || quiet()) {settle();return;}
        const t=Math.min(1,(now-start)/allowed[key].duration);
        render(t,t===1?2:null);
        if(t<1) raf=requestAnimationFrame(tick);
        else {raf=0;frame.dataset.objectMotion='still';}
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
        plates=prepared;
        frame.append(comparison?comparison.root:canvas);
        if(comparison) frame.classList.add('has-movement-comparison');
        settle();return true;
      }).catch(()=>false);
    const controller={
      ready,play,settle,
      seek(next,t) {
        if(!Object.hasOwn(allowed,next) || !Number.isFinite(t)) return;
        cancel();key=next;render(Math.max(0,Math.min(1,t)));frame.dataset.objectMotion='still';
      },
      destroy() {
        destroyed=true;cancel();observer?.disconnect();
        document.removeEventListener('visibilitychange',onQuiet);
        quietQuery.removeEventListener?.('change',onQuiet);
        network?.removeEventListener?.('change',onQuiet);
        (comparison?comparison.root:canvas).remove();
        if(comparison) frame.classList.remove('has-movement-comparison');
        controllers.delete(frame);
      }
    };
    controllers.set(frame,controller);return controller;
  }
  window.FlareObjectMotion=Object.freeze({mount});
})();
