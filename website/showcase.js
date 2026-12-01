/* FLAREMP public experience. Every control renders a complete, stable local example.
   No game connection, package execution, telemetry or external request is made. */
const FlareScenes=(()=>{
  const peach='#ffaf8a',cream='#fff5e8',ink='#10171f',muted='#c3c4c0';
  const assets={street:'urban-street-v2.webp',aerial:'urban-aerial-v2.webp',plaza:'urban-plaza-v2.webp',creator:'urban-creator-v2.webp'};
  let sceneInstance=0;
  const svg=(content,w=800,h=450,label='Illustrative local example')=>{
    const base='arrow-'+label.replace(/[^a-z]/gi,''),id=base+'-'+(++sceneInstance);
    const registered=content.replaceAll('url(#'+base+')','url(#'+id+')');
    return `<svg viewBox="0 0 ${w} ${h}" role="img" aria-label="${label}"><defs><marker id="${id}" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto" markerUnits="strokeWidth"><path d="M0 0L6 3L0 6" fill="none" stroke="${peach}" stroke-width="2"/></marker></defs>${registered}</svg>`;
  };
  const image=(asset,w=800,h=450)=>`<image href="${asset.startsWith('data:')?asset:'./'+asset}" width="${w}" height="${h}" preserveAspectRatio="xMidYMid slice"/>`;
  const line=(d,extra='')=>`<path d="${d}" fill="none" stroke="${peach}" stroke-width="3" stroke-linecap="square" stroke-linejoin="round" ${extra}/>`;
  const dot=(x,y,r=12,solid=true,extra='')=>`<circle cx="${x}" cy="${y}" r="${r}" fill="${solid?peach:ink}" stroke="${cream}" stroke-width="3" ${extra}/>`;
  const text=(x,y,value,extra='')=>`<text x="${x}" y="${y}" ${/\bfill=/.test(extra)?'':`fill="${cream}"`} ${/\bfont-size=/.test(extra)?'':`font-size="${value.length>17?20:24}"`} font-family="Arial,sans-serif" ${extra}>${value}</text>`;
  const plate=(x,y,w,h,extra='')=>`<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${ink}" fill-opacity=".94" stroke="${cream}" stroke-opacity=".45" ${extra}/>`;
  const fact=(label,value)=>`<div class="readout-fact"><span>${label}</span><strong>${value}</strong></div>`;
  const entities=[{id:1,x:25,y:25},{id:2,x:256,y:145},{id:3,x:242,y:30},{id:4,x:85,y:65},{id:5,x:196,y:125},{id:6,x:188,y:47},{id:7,x:110,y:80},{id:8,x:167,y:110}];
  function streaming(range='near',position='downtown'){
    const center=position==='west'?{x:55,y:55}:{x:140,y:90},radius=range==='wide'?80:43;
    const objects=entities.map(o=>({...o,included:Math.hypot(o.x-center.x,o.y-center.y)<=radius}));
    const included=objects.filter(o=>o.included),outside=objects.filter(o=>!o.included);
    const contents=image(assets.aerial,280,180)+`<rect width="280" height="180" fill="${ink}" opacity=".26"/><circle data-radius="${radius}" cx="${center.x}" cy="${center.y}" r="${radius}" fill="${peach}" fill-opacity=".14" stroke="${cream}" stroke-width="2"/>`+
      objects.map(o=>`<g data-object-id="${o.id}" data-included="${o.included}">${o.included?`<path d="M${center.x} ${center.y}L${o.x} ${o.y}" fill="none" stroke="${peach}" stroke-width="2"/>`:''}<circle cx="${o.x}" cy="${o.y}" r="7.5" fill="${o.included?peach:ink}" stroke="${o.included?cream:muted}" stroke-width="2" ${o.included?'':'stroke-dasharray="3 2"'}/><text x="${o.x}" y="${o.y+3}" text-anchor="middle" fill="${o.included?ink:cream}" font-size="8.5" font-weight="700">${o.id}</text></g>`).join('')+
      `<g data-player-center="${center.x},${center.y}"><path d="M${center.x} ${center.y-7}l6 12-6-3-6 3Z" fill="${cream}" stroke="${ink}" stroke-width="2"/></g>`;
    return {svg:svg(contents,280,180,'Nearby objects'),objects,center,radius,caption:`${position==='west'?'West district':'Downtown'} · ${included.length} of 8 illustrative objects included. Not measured game or network data.`,readout:`<div class="included-count"><strong>${included.length}<small>/8</small></strong><span>objects included</span></div><div class="object-lists">${fact('Included · filled markers',included.map(o=>o.id).join(' · '))}${fact('Outside · open markers',outside.map(o=>o.id).join(' · '))}</div><span class="readout-note">Arrow = your position<br>Fixed synthetic objects</span>`};
  }
  const movementStates={
    predict:{name:'Prediction',caption:'The screen estimates a position ahead of the last accepted update.',legend:['Confirmed point','Estimated point'],geometry:line('M100 340L280 340')+line('M280 340L650 340','stroke-dasharray="12 9"')+dot(100,340,9,false)+dot(280,340,14)+dot(650,340,18,false)+text(100,300,'Start')+text(245,395,'Confirmed')+text(555,300,'Estimated'),relation:'Confirmed → estimated',kind:'forecast'},
    reconcile:{name:'Server correction',caption:'The accepted position replaces a rejected estimate. Server authority stays in control.',legend:['Accepted position','Rejected estimate'],geometry:line('M100 340L640 340','stroke-dasharray="10 9"')+dot(640,340,19,false)+line('M623 323L657 357M657 323L623 357')+line('M625 310Q475 250 345 315','marker-end="url(#arrow-Movement)"')+dot(330,330,16)+text(255,395,'Accepted')+text(565,395,'Rejected')+dot(100,340,9,false),relation:'Rejected → accepted',kind:'return'},
    smooth:{name:'Small correction',caption:'Three shrinking visual offsets approach a fixed accepted anchor. Only the display is smoothed.',legend:['Fixed accepted anchor','Shrinking display offsets'],geometry:line('M230 280L620 345M370 330L620 345M505 380L620 345')+dot(230,280,17,false)+dot(370,330,13,false)+dot(505,380,10,false)+dot(620,345,17)+text(188,240,'1')+text(350,285,'2')+text(490,425,'3')+text(565,295,'Anchor'),relation:'Three offsets → one anchor',kind:'converge'},
    interpolate:{name:'Other players',caption:'A separate display marker sits between two confirmed snapshots, A and B.',legend:['Confirmed snapshots A / B','Display between snapshots'],geometry:line('M115 350Q390 270 675 350')+dot(115,350,18)+dot(675,350,18)+`<path d="M390 295l16 16-16 16-16-16Z" fill="${cream}" stroke="${ink}" stroke-width="3" data-display-point="390,311"/>`+text(108,410,'A')+text(666,410,'B')+text(325,260,'Display'),relation:'A → display → B',kind:'between'},
    hold:{name:'Missing update',caption:'The display holds the last accepted point. No position beyond it is invented.',legend:['Last accepted point','Empty next update slot'],geometry:line('M100 340L365 340')+dot(365,340,20)+`<path d="M414 305V375M429 305V375" stroke="${cream}" stroke-width="7"/><rect x="590" y="310" width="64" height="64" fill="none" stroke="${cream}" stroke-width="2" stroke-dasharray="7 6" data-empty-slot="true"/>`+text(270,405,'Last accepted')+text(560,280,'No update'),relation:'Last accepted ■ hold',kind:'stop'}
  };
  function movement(key='predict'){
    const s=movementStates[key]||movementStates.predict;
    return {svg:svg(image(assets.street)+`<path d="M55 250H745L785 440H15Z" fill="${ink}" fill-opacity=".93" stroke="${cream}" stroke-opacity=".3"/>`+`<g data-movement-shape="${s.kind}">${s.geometry}</g>`,800,450,'Movement'),caption:`${s.name} · ${s.caption} Illustrative local example.`,readout:fact(s.name,s.relation)+`<div class="shape-key"><span><i></i>${s.legend[0]}</span><span><i class="open"></i>${s.legend[1]}</span></div>`};
  }
  function regions(key='a'){
    const owner=key==='b'?'b':'a',left=owner==='a';
    let contents=image(assets.aerial)+`<rect width="800" height="450" fill="${ink}" opacity=".27"/><path d="M400 35V415" stroke="${cream}" stroke-width="3" stroke-dasharray="9 8"/>`;
    contents+=`<rect x="30" y="35" width="350" height="380" fill="${peach}" fill-opacity="${left?'.13':'0'}" stroke="${left?peach:cream}" stroke-width="${left?4:2}" ${left?'':'stroke-dasharray="8 7"'}/><rect x="420" y="35" width="350" height="380" fill="${peach}" fill-opacity="${!left?'.13':'0'}" stroke="${!left?peach:cream}" stroke-width="${!left?4:2}" ${!left?'':'stroke-dasharray="8 7"'}/>`;
    contents+=plate(55,58,150,55)+text(73,93,'REGION A')+plate(595,58,150,55)+text(613,93,'REGION B');
    const x=left?200:600;
    contents+=`<g data-authority-owner="${owner}"><rect x="${x-32}" y="210" width="64" height="64" fill="${peach}" stroke="${ink}" stroke-width="3"/>${text(x,251,'1',`text-anchor="middle" fill="${ink}" font-size="26" font-weight="700"`)}</g>`;
    if(key==='prepare')contents+=line('M238 242L580 242','stroke-dasharray="9 7" marker-end="url(#arrow-Serverregions)"')+`<rect x="570" y="210" width="64" height="64" fill="none" stroke="${cream}" stroke-width="3" stroke-dasharray="8 6" data-preparing="b"/>`+plate(302,298,222,50)+text(325,331,'Prepare, do not own');
    if(key==='blocked')contents+=line('M235 242H370')+`<path d="M400 175V305" stroke="${peach}" stroke-width="12" data-barrier="true"/>`+line('M370 287H252','marker-end="url(#arrow-Serverregions)"')+plate(330,335,140,45)+text(355,365,'Interrupted');
    if(key==='b')contents+=line('M200 290Q400 355 583 275','marker-end="url(#arrow-Serverregions)"')+dot(200,242,10,false);
    const messages={a:'Region A is the only authority. Region B is on standby.',prepare:'B prepares, while A remains the only authority.',blocked:'The path stops at the border. A keeps authority.',b:'After validated cutover, only B owns the world state.'};
    return {owner,svg:svg(contents,800,450,'Server regions'),caption:`Planned handover · ${messages[key]||messages.a} No live mesh.`,readout:fact('Single authority',`Region ${owner.toUpperCase()}`)+fact('Other region',key==='prepare'?'Preparing · no write authority':'Standby · no write authority')};
  }
  function groups(key='a'){
    const setup=key==='planned',privateGroup=key==='b',members=setup?[]:privateGroup?['B1','B2']:['A1','A2','A3'];
    let contents=image(assets.plaza);
    if(setup){contents+=`<rect y="100" width="800" height="350" fill="${ink}" fill-opacity=".96"/>`+plate(55,175,270,190)+plate(475,175,270,190)+text(83,212,'PREPARE EVENT')+text(503,212,'CLOSE EVENT')+line('M338 265H460','marker-end="url(#arrow-Worldgroups)"');for(let i=0;i<3;i++)contents+=`<rect x="${82+i*73}" y="250" width="46" height="46" fill="none" stroke="${cream}" stroke-width="2" stroke-dasharray="5 5"/>`;contents+=text(82,334,'No members assigned')+`<path d="M538 260l22 24 48-50" fill="none" stroke="${peach}" stroke-width="5"/>`+text(503,334,'Place released');}
    else{const x=privateGroup?445:30,otherX=privateGroup?30:445;contents+=`<rect x="${otherX}" y="105" width="325" height="295" fill="${ink}" fill-opacity=".55" stroke="${cream}" stroke-width="2" stroke-dasharray="9 8"/><rect x="${x}" y="105" width="325" height="295" fill="none" stroke="${peach}" stroke-width="5" data-active-group="${privateGroup?'b':'a'}"/>`+plate(x+14,117,185,43)+text(x+28,145,privateGroup?'B / PRIVATE EVENT':'A / PUBLIC SQUARE');}
    return {members,svg:svg(contents,800,450,'World groups'),caption:setup?'Planned event lifecycle · prepare an empty event, then close it and release the place. No instance manager is available.':`${privateGroup?'Private event':'Public square'} · synthetic members ${members.join(', ')}. The other group is outside this context.`,readout:setup?fact('Planned lifecycle','Prepare event → close event')+`<div class="member-list empty-members"><span>□</span><span>□</span><span>□</span><small>Membership unassigned</small></div>`:fact('Active context',privateGroup?'B / Private event':'A / Public square')+`<div class="member-list" aria-label="Synthetic members">${members.map(m=>`<span data-member-id="${m}">${m}</span>`).join('')}<small>Synthetic examples</small></div>`};
  }
  function packages(key='preflight'){
    let contents=image(assets.creator);
    contents+=`<path d="M35 220H765L790 440H10Z" fill="${ink}" fill-opacity=".97" stroke="${cream}" stroke-opacity=".4"/>`;
    if(key==='preflight')contents+=`<g data-package-shape="document">`+plate(65,250,265,165)+text(88,282,'PACKAGE DESCRIPTION')+line('M90 307H300M90 326H260M90 345H285')+line('M345 300H445M345 370H445')+plate(450,255,270,65)+text(475,295,'Exact version pin')+plate(450,345,270,65)+text(475,385,'Permissions')+'</g>';
    else if(key==='lifecycle'){contents+='<g data-package-shape="sequence">';for(const [i,name] of ['Start','Tick','Stop'].entries())contents+=plate(55+i*250,285,190,105)+text(150+i*250,345,name,'text-anchor="middle" font-size="24"')+(i<2?line(`M${255+i*250} 338h40`,'marker-end="url(#arrow-Pluginpackages)"'):'');contents+='</g>';}
    else contents+=`<g data-package-shape="closed">`+line('M80 335H260','stroke-dasharray="10 8"')+`<path d="M295 280V390M310 280V390" stroke="${peach}" stroke-width="8"/>`+plate(365,265,360,145)+`<rect x="387" y="285" width="316" height="105" fill="none" stroke="${cream}" stroke-width="2" stroke-dasharray="7 7"/>`+text(545,330,'PUBLIC RUNTIME','text-anchor="middle" font-size="23"')+text(545,367,'PLANNED','text-anchor="middle"')+'</g>';
    const captions={preflight:'Check description, exact version pin and permissions. This returns a metadata plan, not activation.',lifecycle:'Start → Tick → Stop. Fixed local fixture operations, not a general script engine.',runtime:'The public runtime entrance is closed. Third-party activation and production permissions are planned.'};
    return {svg:svg(contents,800,450,'Plugin packages'),caption:`${captions[key]} Illustrative local example.`,readout:fact(key==='runtime'?'Public plugins':key==='lifecycle'?'Local trial':'Package checks',key==='runtime'?'Runtime planned':key==='lifecycle'?'Start → Tick → Stop':'Description + metadata')+`<span class="readout-note">Browser-local illustration<br>No packages are executed</span>`};
  }
  function life(key='civic'){
    const asset=key==='work'?assets.street:key==='home'?assets.aerial:assets.plaza;
    let geometry='';let readout='',caption='';
    if(key==='work'){geometry=line('M150 345L280 345L440 285L650 285','marker-end="url(#arrow-Communityscene)"')+dot(150,345,14)+dot(650,285,14)+plate(75,370,160,50)+text(101,402,'DEPOT')+plate(570,207,160,50)+text(594,240,'MARKET');readout=fact('Delivery route','Depot → market')+`<div class="delivery-nodes"><span>Pickup</span><i></i><span>Deliver</span></div>`;caption='Work & trade · a delivery connects the depot and market. Jobs, companies and trading are planned.';}
    else if(key==='home'){geometry=`<path d="M220 125L475 150L545 310L275 290Z" fill="${peach}" fill-opacity=".2" stroke="${cream}" stroke-width="5" data-private-plot="true"/>`+plate(300,325,220,53)+text(328,359,'PRIVATE PLOT');readout=fact('Your place','One outlined plot')+`<div class="weather-samples"><span><i class="sun"></i>Day / clear</span><span><i class="rain"></i>Evening / rain</span></div>`;caption='Home & weather · one private plot, two day and weather examples. Homes and dynamic weather are planned.';}
    else{geometry=`<rect x="28" y="115" width="320" height="285" fill="none" stroke="${peach}" stroke-width="4"/>`+plate(50,130,245,48)+text(72,162,'COMMUNITY GATHERING');readout=fact('Shared budget','Two planned priorities')+`<div class="budget-bars"><div><span>Public spaces</span><i style="--budget:76%"></i></div><div><span>Community services</span><i style="--budget:48%"></i></div></div>`;caption='Town & government · a waterfront gathering and two shared budget priorities. Community rules and a shared budget are planned.';}
    return {asset,svg:svg(image(asset)+geometry,800,450,'Community scene'),readout,caption};
  }
  function blueprint(selection={mode:'reallife',inventory:true,jobs:false,hud:true}){
    const sandbox=selection.mode==='sandbox',name=sandbox?'Sandbox':'Reallife',rule=sandbox?'Choose either starting district':'Deliver the cargo to open the dock';
    const nodes=sandbox?['West start','East start','Free goal']:['Pickup','Delivery','Open dock'];
    let geometry=`<p class="rule-line">${rule}</p><div class="mode-diagram ${sandbox?'sandbox-diagram':'route-diagram'}" data-mode-shape="${sandbox?'independent-starts':'delivery-chain'}">`;
    if(sandbox)geometry+=`<div class="sandbox-starts"><span>${nodes[0]}</span><span>${nodes[1]}</span></div><div class="independent-goal"><i aria-hidden="true">◇</i>${nodes[2]}</div>`;
    else geometry+=nodes.map((n,i)=>`<span class="rule-node">${n}</span>${i<2?'<i class="node-connector" aria-hidden="true"></i>':''}`).join('');
    geometry+='</div>';
    const server=[];
    if(selection.inventory)server.push('<div class="module-block inventory-block" data-module="inventory" data-target="server"><span>Inventory</span><div class="inventory-slots"><b>Crate</b><b>Key</b></div></div>');
    if(selection.jobs)server.push('<div class="module-block jobs-block" data-module="jobs" data-target="server"><span>Jobs / delivery order</span><strong>Depot <i aria-hidden="true">→</i> Pier</strong></div>');
    const client=selection.hud?'<div class="module-block hud-block" data-module="hud" data-target="client"><span>Custom HUD</span><div class="hud-preview"><strong>FLARE BAY</strong><span>Destination / Pier</span></div></div>':'<div class="empty-module">No client plugins selected</div>';
    return {name,geometry,server:server.join('')||'<div class="empty-module">No server plugins selected</div>',client,summary:`${sandbox?'Custom sandbox':'Reallife vision'} · server: ${[selection.inventory?'Inventory':'',selection.jobs?'Jobs':''].filter(Boolean).join(', ')||'None selected'} · client: ${selection.hud?'Custom HUD':'None selected'}. Planned example only.`};
  }
  function perspective(key='player'){
    if(key==='server')return {svg:regions('a').svg,title:'Server / One accepted state',caption:'A single authority accepts world state. Public server releases are planned.'};
    if(key==='world')return {svg:groups('a').svg,title:'World / A shared place',caption:'A world context decides which synthetic members share an event.'};
    return {svg:movement('predict').svg,title:'Player / A responsive screen',caption:'Local prediction can present movement. A graphical client is planned.'};
  }
  const featureForHash=hash=>({'#platform-client':'sync','#platform-server':'mesh','#platform-creator':'sdk','#tech-streaming':'streaming','#tech-sync':'sync','#tech-mesh':'mesh','#tech-world':'world','#tech-sdk':'sdk'})[hash]||null;
  return {streaming,movement,regions,groups,packages,life,blueprint,perspective,featureForHash,entities};
})();

if(typeof document!=='undefined')(()=>{
  const $=s=>document.querySelector(s),all=s=>[...document.querySelectorAll(s)];
  const root=document.documentElement,reduceMotion=window.matchMedia('(prefers-reduced-motion: reduce)'),connection=window.navigator?.connection;
  const motion=$('#motion-toggle'),featureStage=$('#feature-stage'),features=all('[data-feature]');
  let paused=false,activeFeature='streaming',activeRole='player',view='reading';
  let featureBusyUntil=0,interactionTimer=0;
  const quiet=()=>paused||reduceMotion.matches||connection?.saveData||document.hidden;
  const setPressed=(selector,attribute,value)=>{for(const button of all(selector))button.setAttribute('aria-pressed',String(button.dataset[attribute]===value));};
  function settleAnimation(node){for(const animation of node.getAnimations?.()||[])animation.finish();}
  function feedback(node){
    settleAnimation(node);featureBusyUntil=Date.now()+360;refreshMedia();
    window.clearTimeout(interactionTimer);interactionTimer=window.setTimeout(refreshMedia,360);
    if(!quiet()&&node.animate)node.animate([{transform:'translateY(8px)',opacity:.78},{transform:'none',opacity:1}],{duration:180,easing:'cubic-bezier(.22,.68,0,1)'});
  }
  function paintFeature(name,model,animate=false){
    const diagram=$(`[data-diagram="${name}"]`),readout=$(`[data-readout="${name}"]`),ids={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'};
    diagram.innerHTML=model.svg;readout.innerHTML=model.readout;$(`#${ids[name]}-caption`).textContent=model.caption;
    if(animate)feedback(diagram);
  }
  const choice={range:'near',position:'downtown',sync:'predict',mesh:'a',dimension:'a',sdk:'preflight',life:'civic'};
  const blueprint={mode:'reallife',inventory:true,jobs:false,hud:true};
  function renderBlueprint(animate=false){
    const model=FlareScenes.blueprint(blueprint),node=$('#creator-blueprint');
    node.dataset.mode=blueprint.mode;for(const key of ['inventory','jobs','hud'])node.dataset[key]=blueprint[key]?'on':'off';
    $('[data-blueprint-geometry]').innerHTML=model.geometry;$('[data-server-modules]').innerHTML=model.server;$('[data-client-modules]').innerHTML=model.client;
    $('#blueprint-mode-name').textContent=model.name;$('#blueprint-summary-text').textContent=model.summary;
    setPressed('[data-blueprint-mode]','blueprintMode',blueprint.mode);
    for(const button of all('[data-blueprint-plugin]'))button.setAttribute('aria-pressed',String(blueprint[button.dataset.blueprintPlugin]));
    if(animate)feedback(node);
  }
  function renderLife(animate=false){const model=FlareScenes.life(choice.life);$('[data-life-overlay]').innerHTML=model.svg;$('[data-life-readout]').innerHTML=model.readout;$('#life-caption').textContent=model.caption;$('#reallife-story').dataset.life=choice.life;setPressed('[data-life]','life',choice.life);if(animate)feedback($('[data-life-overlay]'));}
  function selectFeature(name){
    if(!features.some(n=>n.dataset.feature===name))return;
    activeFeature=name;for(const panel of features)panel.hidden=panel.dataset.feature!==name;
    for(const link of all('.feature-nav a')){if(FlareScenes.featureForHash(link.hash)===name)link.setAttribute('aria-current','true');else link.removeAttribute('aria-current');}
    featureStage.dataset.active=name;
  }
  function followHash(focus=false){
    const hash=window.location.hash,name=FlareScenes.featureForHash(hash);
    if(name){selectFeature(name);const panel=$(`[data-feature="${name}"]`);if(hash.startsWith('#platform-'))panel.scrollIntoView({block:'start'});if(focus)panel.focus({preventScroll:true});}
  }
  function renderPerspective(animate=false){
    const model=FlareScenes.perspective(activeRole),focus=$('[data-perspective-focus]');
    focus.innerHTML=`<div class="scene-frame">${model.svg}</div><div class="perspective-caption"><strong>${model.title}</strong><p>${model.caption}</p></div>`;
    $('#signal-stage').dataset.view=view;setPressed('[data-signal-view]','signalView',view);setPressed('[data-perspective]','perspective',activeRole);if(animate)feedback(focus);
  }
  const bind=(attr,valid,action)=>{for(const button of all(`[data-${attr}]`))button.addEventListener('click',()=>{const key=button.getAttribute(`data-${attr}`);if(valid.includes(key))action(key);});};
  bind('life',['work','civic','home'],key=>{choice.life=key;renderLife(true)});
  bind('interest',['near','wide'],key=>{choice.range=key;setPressed('[data-interest]','interest',key);paintFeature('streaming',FlareScenes.streaming(choice.range,choice.position),true)});
  bind('position',['downtown','west'],key=>{choice.position=key;setPressed('[data-position]','position',key);paintFeature('streaming',FlareScenes.streaming(choice.range,choice.position),true)});
  for(const [attr,values,name,renderer] of [['sync',['predict','reconcile','smooth','interpolate','hold'],'sync','movement'],['mesh',['a','prepare','blocked','b'],'mesh','regions'],['dimension',['a','b','planned'],'world','groups'],['sdk',['preflight','lifecycle','runtime'],'sdk','packages']])bind(attr,values,key=>{choice[attr]=key;setPressed(`[data-${attr}]`,attr,key);paintFeature(name,FlareScenes[renderer](key),true)});
  bind('blueprint-mode',['reallife','sandbox'],key=>{blueprint.mode=key;renderBlueprint(true)});
  bind('blueprint-plugin',['inventory','jobs','hud'],key=>{blueprint[key]=!blueprint[key];renderBlueprint(true)});
  bind('signal-view',['cinematic','reading'],key=>{view=key;renderPerspective(true)});
  bind('perspective',['player','server','world'],key=>{activeRole=key;renderPerspective(true)});
  // Native links still own history and scrolling. Reveal a deep-linked panel before default navigation.
  document.addEventListener('click',event=>{
    const link=event.target.closest?.('a[href^="#"]');if(!link)return;
    const name=FlareScenes.featureForHash(link.hash);if(name)selectFeature(name);
    const menu=link.closest('.mobile-menu');if(menu)menu.open=false;
  });
  window.addEventListener('hashchange',()=>followHash(true));

  // One motion control; a paused or quiet page always retains the same final state.
  function syncMotion(){
    root.classList.toggle('pause-motion',paused);root.classList.toggle('quiet-motion',!!quiet());
    motion.setAttribute('aria-pressed',String(paused||reduceMotion.matches));motion.disabled=reduceMotion.matches;
    motion.textContent=reduceMotion.matches?'Motion reduced':paused?'Resume motion':'Pause motion';
    if(quiet()){heroWorld.style.transform='none';for(const node of all('.scene-overlay,.creator-workbench,[data-perspective-focus]'))settleAnimation(node);}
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
    const sceneObserver=new window.IntersectionObserver(entries=>{for(const e of entries)if(e.isIntersecting){e.target.classList.add('scene-entered');sceneObserver.unobserve(e.target);}},{threshold:.1});
    for(const scene of all('.community-photo,.creator-photo'))sceneObserver.observe(scene);
  }
  renderLife();renderBlueprint();paintFeature('streaming',FlareScenes.streaming());paintFeature('sync',FlareScenes.movement());paintFeature('mesh',FlareScenes.regions());paintFeature('world',FlareScenes.groups());paintFeature('sdk',FlareScenes.packages());renderPerspective();
  selectFeature(FlareScenes.featureForHash(window.location.hash)||activeFeature);followHash();
  root.classList.add('experience-ready');syncMotion();
  // Load exactly the same saved summary used by the engineering archive; offline previews never fetch.
  const embedded=$('#embedded-status');
  const statusPromise=embedded?Promise.resolve().then(()=>JSON.parse(embedded.textContent)):fetch('./status.json',{cache:'no-store'}).then(response=>{if(!response.ok)throw Error('snapshot');return response.json()});
  statusPromise.then(data=>{const summary=showcaseStatusText(data);if(summary)$('#showcase-status').textContent=summary;}).catch(()=>{});
})();
