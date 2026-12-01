/* FLAREMP public experience. Every control renders a complete, stable local example.
   No game connection, package execution, telemetry or external request is made. */
// Copy and access boundaries only; all photographic motion is authored in scene-motion.js.
const FlareShowcase=(()=>{
  const assets={street:'urban-street-v2.webp',aerial:'urban-aerial-v2.webp',plaza:'urban-plaza-v2.webp',creator:'urban-creator-v2.webp'};
  const imageURL=asset=>asset.startsWith('data:')?asset:'./'+asset;
  const captions={
    sync:{predict:'Start moving · follow a forward camera move along the street. A local presentation concept, not gameplay.',reconcile:'Server correction · the camera moves ahead, then returns to an accepted view. Illustrative movement concept.',smooth:'Small correction · a short camera adjustment settles gently on the street. Illustrative presentation concept.',interpolate:'Other players · a continuous camera passage follows the street toward the second subject. Illustrative presentation concept.',hold:'Missing update · the camera reaches one view and holds it. No further movement is inferred.'},
    mesh:{a:'At the harbor · the camera settles on the western block. Region A remains the only authority in this planned concept.',prepare:'Approaching a region · the camera approaches the crossing; Region A keeps authority while the next region prepares. Planned handover.',blocked:'Interrupted handover · the camera reaches the crossing, then returns west. Region A keeps authority. Planned concept, not a live transfer.',b:'After handover · the camera crosses to the eastern block. Region B alone would own the accepted state after a validated cutover. Planned concept.'},
    dimension:{a:'Public square · the camera finds the gathering on the left side of the waterfront. A world-group concept, not live membership.',b:'Private event · the camera moves across the same plaza to the gathering by the truck. A separate world-context concept.',planned:'Event setup · the camera opens onto the meeting space. Event preparation and closure are planned, not an available instance manager.'},
    sdk:{preflight:'Package checks · a closer look at the photographed right monitor. Local metadata checks do not activate a package.',lifecycle:'Local trial · the camera passes between the two photographed monitors. Fixed local fixture operations, not a public script engine.',runtime:'Public plugins · the camera returns to the complete creator workspace. A public runtime and third-party activation remain planned.'}
  };
  function streaming(range='near',position='downtown'){return {caption:`${position==='west'?'West district':'Downtown'} · ${range==='wide'?'a wider view opens the surrounding streets':'a closer view settles on one part of the city'}. A camera study of nearby relevance, not live streaming or measured gameplay.`};}
  function feature(attr,key){return {caption:captions[attr]?.[key]||''};}
  function life(key='civic'){
    const names={work:'street',civic:'plaza',home:'aerial'};
    const caption={work:'Work & trade · the street is a setting for planned jobs, companies and trading.',civic:'Town & government · a waterfront gathering is a setting for planned community rules.',home:'Home & weather · a view of city blocks and private places. Homes and dynamic weather are planned.'};
    return {src:imageURL(assets[names[key]||'plaza']),caption:caption[key]||caption.civic};
  }
  function blueprint(selection={mode:'reallife',inventory:true,jobs:false,hud:true}){
    const sandbox=selection.mode==='sandbox',server=[selection.inventory?'Inventory (Crate, Key)':'',selection.jobs?'Jobs (Depot → Pier)':''].filter(Boolean).join(' · ')||'No server plugins selected';
    const client=selection.hud?'Custom HUD / Destination: Pier':'No client plugins selected';
    return {name:sandbox?'Sandbox':'Reallife',rule:sandbox?'Choose either starting district':'Deliver the cargo to open the dock',server,client,summary:`${sandbox?'Custom sandbox':'Reallife vision'} · server: ${[selection.inventory?'Inventory':'',selection.jobs?'Jobs':''].filter(Boolean).join(', ')||'None selected'} · client: ${selection.hud?'Custom HUD':'None selected'}. Planned example only.`};
  }
  function perspective(key='player'){
    if(key==='server')return {src:imageURL(assets.aerial),kind:'mesh',state:'a',title:'Server / One accepted state',caption:'A single authority accepts world state. Public server releases are planned.'};
    if(key==='world')return {src:imageURL(assets.plaza),kind:'world',state:'a',title:'World / A shared place',caption:'A photographic study of a planned shared world context.'};
    return {src:imageURL(assets.street),kind:'sync',state:'predict',title:'Player / A responsive screen',caption:'A photographic movement concept. A graphical client is planned.'};
  }
  const featureForHash=hash=>({'#platform-client':'sync','#platform-server':'mesh','#platform-creator':'sdk','#tech-streaming':'streaming','#tech-sync':'sync','#tech-mesh':'mesh','#tech-world':'world','#tech-sdk':'sdk'})[hash]||null;
  return {streaming,feature,life,blueprint,perspective,featureForHash};
})();

if(typeof document!=='undefined')(()=>{
  const $=s=>document.querySelector(s),all=s=>[...document.querySelectorAll(s)];
  const root=document.documentElement,reduceMotion=window.matchMedia('(prefers-reduced-motion: reduce)'),connection=window.navigator?.connection;
  const motion=$('#motion-toggle'),featureStage=$('#feature-stage'),features=all('[data-feature]');
  let paused=false,activeFeature='streaming',activeRole='player',view='reading';
  let featureBusyUntil=0,interactionTimer=0;
  const quiet=()=>paused||reduceMotion.matches||connection?.saveData||document.hidden;
  const setPressed=(selector,attribute,value)=>{for(const button of all(selector))button.setAttribute('aria-pressed',String(button.dataset[attribute]===value));};
  const pendingScenes=new Set();
  const frameFor=name=>$(`#${{streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name]}-demo`);
  function sceneState(name){return name==='streaming'?{range:choice.range,position:choice.position}:choice[{sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name]];}
  function paintFeature(name,animate=false){
    const attr={sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name];
    const model=name==='streaming'?FlareShowcase.streaming(choice.range,choice.position):FlareShowcase.feature(attr,choice[attr]);
    const frame=frameFor(name),id={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name];
    $(`#${id}-caption`).textContent=model.caption;
    const visible=!frame.closest?.('[hidden]')&&inViewport(frame);
    if(animate&&!visible)pendingScenes.add(name);else pendingScenes.delete(name);
    window.FlareSceneMotion?.show(frame,name,sceneState(name),{animate:animate&&visible});
    if(animate){featureBusyUntil=Date.now()+2400;refreshMedia();window.clearTimeout(interactionTimer);interactionTimer=window.setTimeout(refreshMedia,2400);}
  }
  const choice={range:'near',position:'downtown',sync:'predict',mesh:'a',dimension:'a',sdk:'preflight',life:'civic'};
  const blueprint={mode:'reallife',inventory:true,jobs:false,hud:true};
  function renderBlueprint(animate=false){
    const model=FlareShowcase.blueprint(blueprint),node=$('#creator-blueprint');
    node.dataset.mode=blueprint.mode;for(const key of ['inventory','jobs','hud'])node.dataset[key]=blueprint[key]?'on':'off';
    $('[data-blueprint-geometry]').textContent=model.rule;$('[data-server-modules]').textContent=model.server;$('[data-client-modules]').textContent=model.client;
    $('#blueprint-mode-name').textContent=model.name;$('#blueprint-summary-text').textContent=model.summary;
    setPressed('[data-blueprint-mode]','blueprintMode',blueprint.mode);
    for(const button of all('[data-blueprint-plugin]'))button.setAttribute('aria-pressed',String(blueprint[button.dataset.blueprintPlugin]));

  }
  function renderLife(){const model=FlareShowcase.life(choice.life);$('[data-life-scene] img').src=model.src;$('#life-caption').textContent=model.caption;$('#reallife-story').dataset.life=choice.life;setPressed('[data-life]','life',choice.life);}
  function selectFeature(name,animate=true){
    if(!features.some(n=>n.dataset.feature===name))return;
    activeFeature=name;for(const panel of features)panel.hidden=panel.dataset.feature!==name;
    for(const link of all('.feature-nav a')){if(FlareShowcase.featureForHash(link.hash)===name)link.setAttribute('aria-current','true');else link.removeAttribute('aria-current');}
    featureStage.dataset.active=name;paintFeature(name,animate);
  }
  function followHash(focus=false){
    const hash=window.location.hash,name=FlareShowcase.featureForHash(hash);
    if(name){selectFeature(name);const panel=$(`[data-feature="${name}"]`);if(hash.startsWith('#platform-'))panel.scrollIntoView({block:'start'});if(focus)panel.focus({preventScroll:true});}
  }
  function renderPerspective(animate=false){
    const model=FlareShowcase.perspective(activeRole),focus=$('[data-perspective-focus]');
    if(!focus.querySelector('[data-perspective-photo="player"]'))focus.innerHTML=['player','server','world'].map(role=>{const m=FlareShowcase.perspective(role);return `<div class="scene-frame" data-perspective-photo="${role}"><img src="${m.src}" width="1672" height="941" alt="Original world concept" loading="lazy" decoding="async"></div>`;}).join('')+'<div class="perspective-caption"><strong data-perspective-title></strong><p data-perspective-caption></p></div>';
    for(const frame of focus.querySelectorAll('[data-perspective-photo]'))frame.hidden=frame.dataset.perspectivePhoto!==activeRole;
    focus.querySelector('[data-perspective-title]').textContent=model.title;focus.querySelector('[data-perspective-caption]').textContent=model.caption;
    $('#signal-stage').dataset.view=view;setPressed('[data-signal-view]','signalView',view);setPressed('[data-perspective]','perspective',activeRole);
    window.FlareSceneMotion?.show(focus.querySelector(`[data-perspective-photo="${activeRole}"]`),model.kind,model.state,{animate:animate&&view==='cinematic'});
  }
  const bind=(attr,valid,action)=>{for(const button of all(`[data-${attr}]`))button.addEventListener('click',()=>{const key=button.getAttribute(`data-${attr}`);if(valid.includes(key))action(key);});};
  bind('life',['work','civic','home'],key=>{choice.life=key;renderLife(true)});
  bind('interest',['near','wide'],key=>{choice.range=key;setPressed('[data-interest]','interest',key);paintFeature('streaming',true)});
  bind('position',['downtown','west'],key=>{choice.position=key;setPressed('[data-position]','position',key);paintFeature('streaming',true)});
  for(const [attr,values,name] of [['sync',['predict','reconcile','smooth','interpolate','hold'],'sync'],['mesh',['a','prepare','blocked','b'],'mesh'],['dimension',['a','b','planned'],'world'],['sdk',['preflight','lifecycle','runtime'],'sdk']])bind(attr,values,key=>{choice[attr]=key;setPressed(`[data-${attr}]`,attr,key);paintFeature(name,true)});
  bind('blueprint-mode',['reallife','sandbox'],key=>{blueprint.mode=key;renderBlueprint(true)});
  bind('blueprint-plugin',['inventory','jobs','hud'],key=>{blueprint[key]=!blueprint[key];renderBlueprint(true)});
  bind('signal-view',['cinematic','reading'],key=>{view=key;renderPerspective(true)});
  bind('perspective',['player','server','world'],key=>{activeRole=key;renderPerspective(true)});
  // Native links still own history and scrolling. Reveal a deep-linked panel before default navigation.
  document.addEventListener('click',event=>{
    const link=event.target.closest?.('a[href^="#"]');if(!link)return;
    const name=FlareShowcase.featureForHash(link.hash);if(name)selectFeature(name);
    const menu=link.closest('.mobile-menu');if(menu)menu.open=false;
  });
  window.addEventListener('hashchange',()=>followHash(true));

  // One motion control; a paused or quiet page always retains the same final state.
  function syncMotion(){
    root.classList.toggle('pause-motion',paused);root.classList.toggle('quiet-motion',!!quiet());
    motion.setAttribute('aria-pressed',String(paused||reduceMotion.matches));motion.disabled=reduceMotion.matches;
    motion.textContent=reduceMotion.matches?'Motion reduced':paused?'Resume motion':'Pause motion';
    if(quiet()){heroWorld.style.transform='none';window.FlareSceneMotion?.settle();}
    refreshMedia();scheduleHero();
  }
  motion.addEventListener('click',()=>{if(reduceMotion.matches)return;paused=!paused;syncMotion()});
  reduceMotion.addEventListener('change',syncMotion);connection?.addEventListener?.('change',syncMotion);
  document.addEventListener('visibilitychange',syncMotion);

  // Media controller: finite chapter playback, actual harbor frame seeking, zero startup MP4.
  const films=all('[data-scene-video]'),heroVideo=$('#harbor-video'),heroShell=$('#hero-stage'),heroWorld=$('.hero-world>img');
  const visible=new Set(),requested=new WeakSet(),failed=new WeakSet(),completed=new WeakSet(),pending=new WeakSet();
  let mediaObserver=null,heroFrame=0,hasScrolled=false,heroTarget=0;
  const inViewport=video=>{const r=video.getBoundingClientRect();return r.bottom>0&&r.top<window.innerHeight;};
  function requestVideo(video){if(requested.has(video))return;requested.add(video);video.muted=true;video.preload='auto';video.src=video.dataset.src;video.load();}
  function refreshMedia(){
    // During a selected-state transition, explanation has priority over decorative footage.
    const selected=!quiet()&&Date.now()>=featureBusyUntil?films.find(v=>visible.has(v)&&!failed.has(v)&&!completed.has(v)):null;
    for(const video of films){
      if(video!==selected){video.pause();continue;}
      requestVideo(video);if(pending.has(video)||!video.paused&&!video.ended)continue;
      pending.add(video);
      try{Promise.resolve(video.play()).then(()=>{pending.delete(video);if(quiet()||!visible.has(video))video.pause();},()=>{pending.delete(video);video.classList.remove('is-ready')});}catch{pending.delete(video);video.classList.remove('is-ready');}
    }
  }
  function updateHero(){
    heroFrame=0;const r=heroShell.getBoundingClientRect(),progress=Math.max(0,Math.min(1,-r.top/Math.max(.58*heroShell.offsetHeight,1)));
    if(quiet()||!inViewport(heroShell)){if(heroVideo)heroVideo.pause();return;}
    const compact=window.innerWidth<900;heroWorld.style.transform=`translateY(${progress*(compact?4:10)}px) scale(${1+progress*(compact?.015:.035)})`;
    if(!heroVideo||!hasScrolled||connection?.saveData||failed.has(heroVideo))return;
    requestVideo(heroVideo);
    if(heroVideo.readyState<1||!Number.isFinite(heroVideo.duration))return;
    heroTarget=progress*Math.max(0,heroVideo.duration-.04);
    if(!heroVideo.seeking&&Math.abs(heroVideo.currentTime-heroTarget)>1/30)heroVideo.currentTime=heroTarget;
  }
  function scheduleHero(){if(!heroFrame)heroFrame=window.requestAnimationFrame(updateHero);}
  for(const video of [...films,heroVideo].filter(Boolean)){
    video.muted=true;video.addEventListener('loadeddata',()=>{if(!failed.has(video))video.classList.add('is-ready')});
    video.addEventListener('error',()=>{failed.add(video);video.classList.remove('is-ready');video.pause()});
    video.addEventListener('ended',()=>{completed.add(video);refreshMedia()});
  }
  heroVideo?.addEventListener('loadedmetadata',scheduleHero);heroVideo?.addEventListener('seeked',scheduleHero);
  window.addEventListener('scroll',()=>{if(window.scrollY>0)hasScrolled=true;scheduleHero()},{passive:true});
  window.addEventListener('resize',scheduleHero,{passive:true});
  if(typeof window.IntersectionObserver==='function'){
    mediaObserver=new window.IntersectionObserver(entries=>{for(const e of entries){if(e.isIntersecting&&e.intersectionRatio>=.18)visible.add(e.target);else visible.delete(e.target);}refreshMedia();},{threshold:[0,.18]});
    for(const video of films)mediaObserver.observe(video);
    const featureObserver=new window.IntersectionObserver(entries=>{for(const entry of entries){const name=entry.target.closest('[data-feature]')?.dataset.feature;if(entry.isIntersecting&&name===activeFeature&&pendingScenes.has(name))paintFeature(name,true);}},{threshold:.18});
    for(const name of ['streaming','sync','mesh','world','sdk'])featureObserver.observe(frameFor(name));
    const sceneObserver=new window.IntersectionObserver(entries=>{for(const e of entries)if(e.isIntersecting){e.target.classList.add('scene-entered');sceneObserver.unobserve(e.target);}},{threshold:.1});
    for(const scene of all('.community-photo,.creator-photo'))sceneObserver.observe(scene);
  }
  renderLife();renderBlueprint();for(const name of ['streaming','sync','mesh','world','sdk'])paintFeature(name,false);renderPerspective();
  selectFeature(FlareShowcase.featureForHash(window.location.hash)||activeFeature);followHash();
  root.classList.add('experience-ready');syncMotion();
  // Load exactly the same saved summary used by the engineering archive; offline previews never fetch.
  const embedded=$('#embedded-status');
  const statusPromise=embedded?Promise.resolve().then(()=>JSON.parse(embedded.textContent)):fetch('./status.json',{cache:'no-store'}).then(response=>{if(!response.ok)throw Error('snapshot');return response.json()});
  statusPromise.then(data=>{const summary=showcaseStatusText(data);if(summary)$('#showcase-status').textContent=summary;}).catch(()=>{});
})();
