/* Public examples describe states; they do not execute platform or game code. */
const FlareShowcase=(()=>{
  const assets={street:'urban-street-v2.webp',aerial:'urban-aerial-v2.webp',plaza:'urban-plaza-v2.webp',creator:'urban-creator-v2.webp'};
  const imageURL=asset=>asset.startsWith('data:')?asset:'./'+asset;
  const objects=[{id:'character',name:'Your character',near:true,wide:true},{id:'van',name:'Nearby van',near:true,wide:true},{id:'barrier',name:'Road barrier',near:true,wide:true},{id:'coupe',name:'Parked coupe',near:false,wide:true},{id:'truck',name:'Food truck',near:false,wide:true},{id:'crane',name:'Harbor crane',near:false,wide:false}];
  // Original schematic city language, isolated from the engineering archive.
  // Geometry and readable HTML share the same illustrative state model.
  const badge=(color,label)=>`<span><i style="--key:${color}"></i>${label}</span>`;
  const mint='#74f9dd',pink='#ff8db7',amber='#ffca94',muted='#63738e';
  const tower=(x,y,w,h,color,active=false)=>{const depth=Math.round(w*.45);return `<g opacity="${active?1:.55}"><path d="M${x} ${y}l${depth}-11h${w}l-${depth} 11Z" fill="#34465c" stroke="${color}" stroke-opacity=".7"/><path d="M${x} ${y}h${w}v${h}h-${w}Z" fill="#152a3e" stroke="${color}" stroke-opacity=".65"/><path d="M${x+w} ${y}l${depth}-11v${h}l-${depth} 11Z" fill="#0a1729" stroke="${color}" stroke-opacity=".45"/><path d="M${x+7} ${y+12}h${w-14}M${x+7} ${y+25}h${w-14}M${x+7} ${y+38}h${w-14}" stroke="${color}" stroke-opacity="${active?.8:.25}" stroke-width="2"/><circle cx="${x+w-7}" cy="${y+h-9}" r="2" fill="${color}"/></g>`;};
  function city(kind,content){
    const id='flare-scene-'+kind;
    const urban=kind==='streaming'||kind==='sync';
    const accent={mesh:'#74f9dd',world:'#ff8db7',sdk:'#ffca94'}[kind]||'#ffb795';
    const horizon=urban?`<ellipse cx="490" cy="80" rx="164" ry="88" fill="url(#${id}-glow)"/>
      <circle cx="510" cy="49" r="37" fill="#ffb795" opacity=".8"/>
      <path d="M0 88q100-12 210 0t230-2t200-1v22H0Z" fill="#1f2c42" opacity=".68"/>
      <path d="M0 103V65h24V44h23v39h18V60h20v44m20-2V75h28V49h21v52m21 2V69h23V39h18v31h24v33m173 0V74h20V52h25v51m96 0V60h27V35h23v41h20V55h16v48" fill="#15273b" stroke="#52617c" stroke-width="1"/>
      <path d="M0 103V65h24V44h23v39h18V60h20v44m20-2V75h28V49h21v52m21 2V69h23V39h18v31h24v33m173 0V74h20V52h25v51m96 0V60h27V35h23v41h20V55h16v48" fill="url(#${id}-windows)" opacity=".6"/>
      <path d="M0 102H640" stroke="#f8ad9f" stroke-opacity=".34"/>`:
      `<ellipse cx="320" cy="155" rx="280" ry="118" fill="url(#${id}-glow)" opacity=".36"/>
      <path d="M0 102Q320-10 640 102M0 124Q320 18 640 124M0 151Q320 45 640 151" fill="none" stroke="${accent}" stroke-opacity=".14"/>
      <path d="M0 104H640" stroke="${accent}" stroke-opacity=".32"/>
      <path d="M0 105H640V260H0Z" fill="#0c1729" fill-opacity=".35"/>`;
    return `<svg viewBox="0 0 640 260" aria-hidden="true" focusable="false"><defs>
      <linearGradient id="${id}-sky" x2="0" y2="1"><stop stop-color="#332743"/><stop offset=".49" stop-color="#151e35"/><stop offset="1" stop-color="#081523"/></linearGradient>
      <radialGradient id="${id}-glow"><stop stop-color="#ffc293" stop-opacity=".58"/><stop offset=".56" stop-color="#fc8caa" stop-opacity=".23"/><stop offset="1" stop-color="#fb6caa" stop-opacity="0"/></radialGradient>
      <pattern id="${id}-grid" width="40" height="32" patternUnits="userSpaceOnUse"><path d="M40 0H0V32" fill="none" stroke="#7aa4c4" stroke-opacity=".11"/></pattern>
      <pattern id="${id}-windows" width="12" height="11" patternUnits="userSpaceOnUse"><path d="M4 3h3" stroke="#ffbe9d" stroke-opacity=".4" stroke-width="2"/></pattern>
    </defs>
    <path d="M0 0H640V260H0Z" fill="url(#${id}-sky)"/>
    ${horizon}
    <path d="M0 105H640V260H0Z" fill="url(#${id}-grid)" opacity=".48"/>
    <path d="M0 254 166 105M640 254 474 105M0 230H640M0 174H640" stroke="#6e83a3" stroke-opacity=".15" fill="none"/>
    <path d="M17 16h26M17 16v26M623 16h-26M623 16v26M17 244h26M17 244v-26M623 244h-26M623 244v-26" fill="none" stroke="${accent}" stroke-opacity=".42" stroke-width="1"/>
    <path d="M0 259H640" stroke="${accent}" stroke-opacity=".38" stroke-width="2"/>
    ${content}</svg>`;
  }
  function scene(kind,key,model){
    let art='',legend='';
    if(kind==='streaming'){
      const positions=[[314,175],[362,172],[252,201],[155,135],[466,193],[565,125]];
      const radius=key==='wide'?213:103;
      art=`<g fill="#1e3047" stroke="#45607c"><path d="M66 107h109v42H66zM71 181h100v45H71zM435 111h92v42h-92zM489 205h86v33h-86z"/><path d="M20 164H620M204 102V250M414 102V250" fill="none" stroke="#64718a" stroke-width="5"/></g><ellipse cx="314" cy="175" rx="${radius}" ry="${radius*.34}" fill="#74f9dd0d" stroke="${mint}" stroke-width="2" stroke-dasharray="6 6" data-scene-reveal/><g fill="none" stroke="${mint}" stroke-opacity=".5">${objects.map((o,i)=>model.included.includes(o.id)?`<path d="M314 175L${positions[i].join(' ')}"/>`:'').join('')}</g>${objects.map((o,i)=>{const [x,y]=positions[i],on=model.included.includes(o.id),color=i===0?pink:on?mint:muted;return `<g data-scene-object="${o.id}" data-visible="${on}" data-scene-reveal transform="translate(${x} ${y})" opacity="${on?1:.4}"><circle r="15" fill="${on?'#163e40':'#182438'}" stroke="${color}" stroke-width="2"/><path d="${i===0?'M-7 8V3Q0-3 7 3V8M-3-7a3 3 0 1 0 6 0a3 3 0 1 0-6 0':i===2?'M-8 5L0-8L8 5ZM-4 5V9M4 5V9':i===5?'M-8 6V-8H6M-4-7V6M-9 7H8':'M-8-4H6L10 2V6H-10V1ZM-5 6V9M6 6V9'}" fill="none" stroke="${color}" stroke-width="1.7"/></g>`;}).join('')}`;
      legend=badge(pink,'You')+badge(mint,key==='wide'?'Wider relevance area':'Nearby relevance area')+badge(muted,'Outside objects stay dim');
    }else if(kind==='sync'){
      const states={predict:{accepted:260,display:470,start:190,ghost:0,label:'Estimate ahead of confirmation'},reconcile:{accepted:300,display:300,start:500,ghost:500,label:'Rejected estimate → accepted state'},smooth:{accepted:360,display:360,start:410,ghost:410,label:'Small visual offset → accepted state'},interpolate:{accepted:470,display:325,start:180,ghost:180,label:'Display between snapshots A and B'},hold:{accepted:480,display:230,start:230,ghost:0,label:'Display holds the last received state'}};
      const m=states[key]||states.predict;
      art=`<path d="M55 175H585" stroke="#31435d" stroke-width="40"/><path d="M55 157H585M55 193H585" stroke="#68839d" stroke-width="1.5"/><path d="M55 175H585" stroke="#91a1b3" stroke-dasharray="14 14" stroke-opacity=".45"/>${key==='interpolate'?'<path d="M180 144H470" stroke="#ffca94" stroke-width="3" stroke-dasharray="5 5"/><circle cx="180" cy="175" r="11" fill="none" stroke="#ffca94" stroke-width="3"/>':''}${m.ghost?`<circle cx="${m.ghost}" cy="175" r="17" fill="none" stroke="${pink}" stroke-width="2" stroke-dasharray="4 4" opacity=".5"/>`:''}<path d="M${m.accepted} 121L${m.accepted+12} 133L${m.accepted} 145L${m.accepted-12} 133Z" fill="${mint}"/><path d="M${m.accepted} 145V159" stroke="${mint}" stroke-width="2"/><g data-motion-marker data-enter-x="${m.start-m.display}" data-display-position="${m.display}"><circle cx="${m.display}" cy="175" r="17" fill="#412742" stroke="${pink}" stroke-width="3"/><circle cx="${m.display}" cy="175" r="5" fill="${pink}"/></g>${key==='hold'?`<path d="M221 210V228M239 210V228" stroke="${pink}" stroke-width="5"/>`:key==='reconcile'?`<path d="M487 205L513 231M513 205L487 231" stroke="${pink}" stroke-width="3"/>`:''}`;
      legend=badge(pink,'Display')+badge(mint,'Accepted state')+`<strong>${m.label}</strong>`;
    }else if(kind==='mesh'){
      const b=model.owner==='b',cx=b?474:166,activeA=!b?mint:muted,activeB=b?mint:muted;
      const board=(x,color,active)=>`<path d="M${x} 157l102-54 116 54-102 59Z" fill="${active?'#193d45':'#1a2a3c'}" stroke="${color}" stroke-width="2"/><path d="M${x} 157v19l116 60v-20M${x+218} 157v19l-102 60" fill="${active?'#0c2932':'#101d2e'}" stroke="${color}" stroke-opacity=".55"/><path d="M${x+30} 158l72-38 87 38-73 42Z" fill="none" stroke="${color}" stroke-opacity=".28"/>`;
      art=`<path d="M0 238L250 106M640 238L390 106" stroke="${mint}" stroke-opacity=".11" stroke-width="2"/><path d="M320 117v127" stroke="${key==='blocked'?pink:'#74869d'}" stroke-dasharray="3 6" opacity=".55"/>
        ${board(45,activeA,!b)}${board(377,activeB,b)}
        ${tower(107,107,39,73,activeA,!b)}${tower(151,115,31,58,activeA,!b)}${tower(438,107,39,73,activeB,b)}${tower(482,115,31,58,activeB,b)}
        <path d="M178 219H462" fill="none" stroke="#678394" stroke-width="3" stroke-dasharray="5 7" opacity=".4"/>
        ${key==='prepare'?`<path d="M230 219h182" stroke="${amber}" stroke-width="3" stroke-dasharray="8 5" data-scene-reveal/><path d="M407 213l9 6-9 6" fill="none" stroke="${amber}" stroke-width="2"/>`:key==='blocked'?`<path d="M230 219h72m6-11 24 24m0-24-24 24" stroke="${pink}" stroke-width="3" fill="none"/>`:key==='b'?`<path d="M230 219h182m-10-6 10 6-10 6" stroke="${mint}" stroke-width="3" fill="none"/>`:''}
        <g data-motion-marker data-enter-x="${b?-308:0}" data-scene-owner="${model.owner}"><path d="M${cx} 189l17 9v20l-17 9-17-9v-20Z" fill="#113d3d" stroke="${mint}" stroke-width="2"/><path d="M${cx-7} 207l5 5 10-11" fill="none" stroke="${mint}" stroke-width="3"/></g>`;
      legend=badge(mint,'Single writer: Region '+model.owner.toUpperCase())+badge(key==='blocked'?pink:amber,{a:'B waiting',prepare:'B ready · awaiting cutover',blocked:'Cutover blocked · A retains control',b:'A released write permission'}[key]);
    }else if(kind==='world'){
      const privateGroup=key==='b',setup=key==='planned';
      const plaza=(x,color,active)=>`<path d="M${x} 168l124-60 123 60-123 68Z" fill="${active?'#173d43':'#1a2a3d'}" stroke="${color}" stroke-width="2"/><path d="M${x} 168v14l124 68v-14m123-68v14l-123 68" fill="${active?'#102830':'#101c2f'}" stroke="${color}" stroke-opacity=".48"/><path d="M${x+30} 168l94-44 92 44-92 51Z" fill="none" stroke="${color}" stroke-opacity=".25"/>`;
      art=`${plaza(46,!setup&&!privateGroup?mint:muted,!setup&&!privateGroup)}${plaza(347,privateGroup?pink:muted,privateGroup)}
        <path d="M318 117v130" stroke="#7387a2" stroke-dasharray="4 6" opacity=".5"/>
        <path d="M92 159l47-23 47 23-47 27Z" fill="#283e51" stroke="${mint}" stroke-opacity=".55"/><path d="M139 135v-22m-47 46v-20l47-23 47 23v20" fill="none" stroke="${mint}" stroke-opacity=".35"/>
        <path d="M405 164l48-25 46 25-46 26Z" fill="#3e344f" stroke="${pink}" stroke-opacity=".6"/><path d="M405 164v-21l48-25 46 25v21M453 118v-20" fill="none" stroke="${pink}" stroke-opacity=".35"/>
        ${setup?`<path d="M450 167h31m-16-16v32" stroke="${amber}" stroke-width="3"/><path d="M416 180l49-24 48 24-48 27Z" fill="none" stroke="${amber}" stroke-dasharray="5 5"/>`:model.members.map((name,i)=>{const x=(privateGroup?422:123)+i*42,y=193+(i%2?12:0);return `<g data-scene-member="${name.toLowerCase()}" data-scene-reveal><path d="M${x} ${y-10}l10 5v12l-10 5-10-5V${y-5}Z" fill="${privateGroup?'#673452':'#1d5b5e'}" stroke="${privateGroup?pink:mint}" stroke-width="2"/><circle cx="${x}" cy="${y-4}" r="3" fill="${privateGroup?pink:mint}"/></g>`;}).join('')}`;
      legend=badge(mint,'Public context')+badge(pink,'Private context')+`<strong>${setup?'Setup · no members assigned':model.members.length+' illustrative members in '+(privateGroup?'private':'public')+' context'}</strong>`;
    }else{
      const fixture=key==='lifecycle',runtime=key==='runtime';
      const box=(x,y,w,h,color,content='')=>`<path d="M${x} ${y}l14-10h${w}v${h}l-14 10h-${w}Z" fill="#172b40" stroke="${color}" stroke-width="2"/><path d="M${x} ${y}h${w}v${h}M${x+w} ${y}l14-10" fill="none" stroke="${color}" opacity=".45"/>${content}`;
      art=runtime?`${box(245,125,136,82,muted)}<path d="M292 160V148a21 21 0 0 1 42 0v12M286 160H340V195H286Z" fill="#302b41" stroke="${amber}" stroke-width="3"/><path d="M115 171H230M405 171H525" stroke="${muted}" stroke-dasharray="6 7" stroke-width="2"/>`:fixture?`<path d="M130 178H510" stroke="${mint}" stroke-width="3"/>${[110,270,430].map((x,i)=>box(x,133,85,76,[mint,amber,pink][i],`<g data-scene-reveal><circle cx="${x+43}" cy="168" r="17" fill="${[mint,amber,pink][i]}" opacity=".13"/><path d="${i===0?`M${x+38} 156l17 12-17 12Z`:i===1?`M${x+33} 168H${x+53}M${x+43} 158V178`:`M${x+35} 160h16v16h-16Z`}" fill="none" stroke="${[mint,amber,pink][i]}" stroke-width="3"/></g>`)).join('')}`:`<path d="M219 176H278M362 176H420" stroke="${mint}" stroke-width="3"/>${box(75,135,130,78,pink,'')}${box(284,146,64,59,mint,`<path d="M300 176l9 9 18-21" fill="none" stroke="${mint}" stroke-width="4"/>`)}${box(436,126,112,39,mint)}${box(436,186,112,39,amber)}<g data-scene-reveal><path d="M100 157h82M100 174h56M100 191h68" stroke="${pink}" stroke-width="3"/></g>`;
      legend=fixture?badge(mint,'Start')+badge(amber,'Tick')+badge(pink,'Stop · fixed local fixture'):runtime?badge(amber,'Public runtime · planned')+badge(muted,'No package activation'):badge(pink,'Package 1.0.0')+badge(mint,'Version review')+badge(amber,'Permission review');
    }
    return `<div class="concept-scene-art">${city(kind,art.replace(/\n\s*\n/g,'\n'))}</div><div class="concept-scene-key">${legend}</div>`;
  }
  const step=(label,value)=>`<li><span>${label}</span><strong>${value}</strong></li>`;
  const result=(title,body,note,kind='')=>`<div class="state-result ${kind}"><strong>${title}</strong><p>${body}</p><small>${note}</small></div>`;
  function streaming(key='near'){
    const range=key==='wide'?'wide':'near',inside=objects.filter(o=>o[range]),outside=objects.filter(o=>!o[range]);
    const bucket=(label,list,included)=>`<div class="object-bucket"><h4>${label}<span>${list.length}</span></h4><ul>${list.map(o=>`<li data-example-object="${o.id}" data-included="${included}"><strong>${o.name}</strong><span>${included?'Included':'Outside'}</span></li>`).join('')}</ul></div>`;
    return {html:`<div class="state-head"><strong>${inside.length} of ${objects.length} example objects included</strong><small>Illustrative set · not server capacity</small></div><div class="object-buckets">${bucket('Included',inside,true)}${bucket('Outside',outside,false)}</div>`,summary:`${range==='wide'?'Wider area':'Nearby'} includes ${inside.map(o=>o.name.toLowerCase()).join(', ')}. These are illustrative objects, not a player or performance measurement.`,included:inside.map(o=>o.id),outside:outside.map(o=>o.id)};
  }
  const movement={
    predict:{title:'Shown before confirmation',steps:['Move forward','Waiting for server','Estimated position'],body:'Your input appears immediately. The server has not confirmed this estimate yet.',note:'Estimate · not authoritative',result:'prediction'},
    reconcile:{title:'Rejected estimate replaced',steps:['Movement estimate','Estimate rejected','Accepted position'],body:'Discard the rejected estimate and rebuild the display from the accepted server position.',note:'The server decides the accepted state',result:'correction'},
    smooth:{title:'Only the display eases back',steps:['Small accepted correction','Logical state updated','Visual offset fades'],body:'The accepted state is already fixed. A small display offset is eased away.',note:'Display-only adjustment',result:'smoothing'},
    interpolate:{title:'A position between snapshots',steps:['Snapshots A and B','Both accepted','Display between A and B'],body:'Remote movement is drawn between two received states instead of inventing a new server state.',note:'Presentation between accepted updates',result:'interpolation'},
    hold:{title:'Hold the last received position',steps:['No new snapshot','No newer update received','Keep last position'],body:'Wait at the last received position. The client does not invent a future position.',note:'Missing update · no extrapolation',result:'hold'}
  };
  function sync(key='predict'){
    const m=movement[key]||movement.predict;
    return {html:`<ol class="movement-steps" aria-label="Input, check and visible result">${m.steps.map((v,i)=>step(['Input','Check','Display'][i],v)).join('')}</ol><div data-movement-result="${m.result}">${result(m.title,m.body,m.note)}</div>`,summary:`${m.title}. ${m.body}`,result:m.result};
  }
  function mesh(key='a'){
    if(!['a','prepare','blocked','b'].includes(key))key='a';
    const owner=key==='b'?'b':'a',states={a:['Active writer','Waiting'],prepare:['Active writer','Ready · waiting for cutover'],blocked:['Active writer','Waiting · handover stopped'],b:['Standby','Active writer']}[key];
    const note={a:'B has no write permission.',prepare:'Preparing B does not give it write permission.',blocked:'No cutover occurred. A remains the only writer.',b:'After validated cutover, A gives up write permission.'}[key];
    return {owner,html:`<div class="authority-summary"><span>Exactly one active writer</span><strong>Region ${owner.toUpperCase()}</strong></div><div class="region-cards">${['a','b'].map((r,i)=>`<article class="region-state" data-region="${r}" data-writer="${r===owner}"><h4>Region ${r.toUpperCase()}</h4><strong>${states[i]}</strong><small>${r===owner?'Write permission granted':'No write permission'}</small></article>`).join('')}</div><p class="state-note">${note} <span>Planned handover concept.</span></p>`,summary:`Region ${owner.toUpperCase()} is the only active writer. ${note} Live regional handover remains planned.`};
  }
  const members={a:['Alex','Morgan','Sam'],b:['Riley','Taylor']};
  function world(key='a'){
    const setup=key==='planned',active=setup?[]:members[key==='b'?'b':'a'],other=setup?[]:members[key==='b'?'a':'b'];
    const context=setup?'Event setup':key==='b'?'Private event':'Public square';
    return {members:active,html:`<div class="state-head"><strong>${context}</strong><small>${setup?'Planned lifecycle':'Illustrative members · not live players'}</small></div><div class="group-context"><div><span class="state-label">Members in this context</span>${active.length?`<ul class="participant-list">${active.map(m=>`<li data-example-member="${m.toLowerCase()}">${m}</li>`).join('')}</ul>`:'<p class="empty-context">No members assigned</p>'}</div><div><span class="state-label">${setup?'Lifecycle goal':'Other context'}</span><p>${setup?'Prepare the context, then close it and release membership.':other.join(' · ')}</p></div></div><p class="state-note">${setup?'Instance preparation and closure are planned.':'Dimension filtering is a local foundation; automatic event instances remain planned.'}</p>`,summary:`${context}: ${setup?'no members assigned; instance lifecycle is planned':active.join(', ')+' are in the illustrative context; '+other.join(', ')+' are outside it'}.`};
  }
  function sdk(key='preflight'){
    if(!['preflight','lifecycle','runtime'].includes(key))key='preflight';
    const states={preflight:{title:'Metadata review',body:'Compare an exact version and requested permissions with an operator’s selection.',note:'Review only · no package activation',status:'Local data example'},lifecycle:{title:'Fixed local fixture',body:'Start, tick and stop use bounded original test operations. No general script engine runs here.',note:'Illustration only · no code is executed by this page',status:'Local fixture only'},runtime:{title:'Public runtime planned',body:'A public TypeScript plugin runtime and third-party activation are not available.',note:'No public runtime or activation',status:'Not available'}};
    const m=states[key];
    return {phase:key,html:`<div class="package-card"><div class="state-head"><strong>community-tools <span>1.0.0</span></strong><small>Illustrative package</small></div><dl class="package-facts"><div><dt>Requested permissions</dt><dd><code>world.read</code><code>events.publish</code></dd></div><div><dt>Check / runtime status</dt><dd>${m.status}</dd></div></dl></div>${key==='lifecycle'?'<ol class="fixture-steps" aria-label="Local fixture lifecycle"><li>Start</li><li>Tick</li><li>Stop</li></ol>':''}${result(m.title,m.body,m.note,key==='runtime'?'state-unavailable':'')}`,summary:`${m.title}. ${m.body} ${m.note}.`};
  }
  function feature(name,key){const model=(name==='streaming'?streaming:name==='sync'?sync:name==='mesh'?mesh:name==='world'?world:sdk)(key);return {...model,scene:scene(name,key,model)};}
  function blueprint(selection={mode:'custom',inventory:true,jobs:false,hud:true}){
    const sandbox=selection.mode==='sandbox',server=[selection.inventory?'Inventory (Crate, Key)':'',selection.jobs?'Jobs (optional task example)':''].filter(Boolean).join(' · ')||'No server plugins selected';
    const client=selection.hud?'Custom HUD / optional interface example':'No client plugins selected';
    return {name:sandbox?'Sandbox':'Custom gamemode',rule:sandbox?'Define open-ended activities for your community.':'Define your own rules, goals and progression.',server,client,summary:`${sandbox?'Sandbox':'Custom gamemode'} · optional server examples: ${[selection.inventory?'Inventory':'',selection.jobs?'Jobs':''].filter(Boolean).join(', ')||'None selected'} · optional client example: ${selection.hud?'Custom HUD':'None selected'}. Public runtime planned.`};
  }
  function perspective(key='player'){
    if(key==='server')return {src:imageURL(assets.aerial),title:'Server / One accepted state',caption:'The local foundation owns authoritative state. Public server releases are planned.'};
    if(key==='world')return {src:imageURL(assets.plaza),title:'World / A shared context',caption:'Visibility and membership belong to platform concepts; each server defines its gameplay.'};
    return {src:imageURL(assets.street),title:'Player / A presentation',caption:'Prediction and interpolation are presentation concepts. A graphical client is planned.'};
  }
  const featureForHash=hash=>({'#platform-client':'sync','#platform-server':'mesh','#platform-creator':'sdk','#tech-streaming':'streaming','#tech-sync':'sync','#tech-mesh':'mesh','#tech-world':'world','#tech-sdk':'sdk','#feature-panel-streaming':'streaming','#feature-panel-sync':'sync','#feature-panel-mesh':'mesh','#feature-panel-world':'world','#feature-panel-sdk':'sdk'})[hash]||null;
  return {feature,blueprint,perspective,featureForHash,streaming,sync,mesh,world,sdk};
})();

if(typeof document!=='undefined')(()=>{
  const $=s=>document.querySelector(s),all=s=>[...document.querySelectorAll(s)];
  const root=document.documentElement,reduceMotion=window.matchMedia('(prefers-reduced-motion: reduce)'),connection=window.navigator?.connection;
  const motion=$('#motion-toggle'),featureStage=$('#feature-stage'),features=all('[data-feature]'),storyLinks=all('[data-scroll-feature]'),storySteps=all('[data-story-feature]'),storyItems=all('[data-scroll-feature],[data-story-feature]');
  const storyChoice={streaming:['range','interest'],sync:['sync','sync'],mesh:['mesh','mesh'],world:['dimension','dimension'],sdk:['sdk','sdk']};
  let paused=false,activeFeature='streaming',activeRole='player',view='reading',previewFeature=null,storyDirty=true;
  let featureBusyUntil=0;
  const quiet=()=>paused||reduceMotion.matches||connection?.saveData||document.hidden;
  const setPressed=(selector,attribute,value)=>{
    for(const button of all(selector)){
      const selected=button.dataset[attribute]===value;
      button.setAttribute('aria-pressed',String(selected));
      if(!selected||!button.closest('.feature-controls'))continue;
      const rail=button.closest('.choices');
      if(!rail?.clientWidth||rail.scrollWidth<=rail.clientWidth)continue;
      const item=button.getBoundingClientRect(),viewport=rail.getBoundingClientRect();
      if(item.left<viewport.left)rail.scrollLeft-=viewport.left-item.left;
      else if(item.right>viewport.right)rail.scrollLeft+=item.right-viewport.right;
    }
  };
  const stateAnimations=new Map();
  function settleStateAnimations(){for(const animations of stateAnimations.values())for(const animation of animations)animation.cancel();stateAnimations.clear();}
  function animateState(name,panel,scene){
    const animations=new Set();stateAnimations.set(name,animations);
    const run=(node,frames,delay=0,duration=440)=>{if(!node?.animate)return;const animation=node.animate(frames,{duration,delay,easing:'cubic-bezier(.2,.8,.2,1)'});animations.add(animation);animation.onfinish=()=>{animations.delete(animation);if(!animations.size&&stateAnimations.get(name)===animations)stateAnimations.delete(name);};};
    run(scene.querySelector('.concept-scene-art svg'),[{opacity:.64,filter:'brightness(.72) saturate(.7)'},{opacity:1,filter:'none'}],0,540);
    for(const [i,node] of [...scene.querySelectorAll('[data-scene-reveal]')].entries())run(node,[{opacity:.08,filter:'brightness(1.8)'},{opacity:Number(node.getAttribute('opacity')||1),filter:'brightness(1)'}],Math.min(i*55,275),480);
    for(const node of scene.querySelectorAll('[data-motion-marker]')){const offset=Number(node.getAttribute('data-enter-x')||0);run(node,offset?[{transform:`translateX(${offset}px)`,opacity:.45},{transform:'translateX(0)',opacity:1}]:[{opacity:.25},{opacity:1}],0,500);}
    for(const [i,node] of [...panel.querySelectorAll('.object-bucket li,.participant-list li,.fixture-steps li')].entries())run(node,[{opacity:.1,transform:'translateY(12px)'},{opacity:1,transform:'none'}],Math.min(i*55,275));
    for(const [i,node] of [...panel.querySelectorAll('.movement-steps li')].entries())run(node,[{opacity:.3,transform:'translateY(10px)',backgroundColor:'#74f9dd25'},{opacity:1,transform:'none',backgroundColor:'transparent'}],i*70);
    for(const node of panel.querySelectorAll('.state-result,.region-state[data-writer="true"],.package-card'))run(node,[{opacity:.2,transform:'translateY(12px)'},{opacity:1,transform:'none'}],80);
  }
  function paintFeature(name,animate=false){
    const key=name==='streaming'?choice.range:choice[{sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name]];
    const model=FlareShowcase.feature(name,key),panel=$(`[data-state-panel="${name}"]`),scene=$(`[data-feature-scene="${name}"]`);
    for(const animation of stateAnimations.get(name)||[])animation.cancel();stateAnimations.delete(name);
    panel.innerHTML=model.html;panel.dataset.state=key;
    scene.innerHTML=model.scene.replace('<div class="concept-scene-key">','<div class="scene-state-overlay" aria-hidden="true"><strong></strong><span></span></div><div class="concept-scene-key">');scene.dataset.state=key;
    const step=storySteps.find(node=>node.dataset.storyFeature===name&&node.dataset.storyState===key);
    const overlay=scene.querySelector('.scene-state-overlay');
    if(overlay){overlay.querySelector('strong').textContent=step?.dataset.storyTitle||'';overlay.querySelector('span').textContent=step?.dataset.storyNote||'';}
    for(const node of storySteps){if(node.dataset.storyFeature===name&&node.dataset.storyState===key)node.setAttribute('aria-current','step');else node.removeAttribute('aria-current');}
    const id={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name];
    $(`#${id}-caption`).textContent=model.summary;
    if(animate&&!quiet())animateState(name,panel,scene);
  }
  const choice={range:'near',sync:'predict',mesh:'a',dimension:'a',sdk:'preflight'};
  const blueprint={mode:'custom',inventory:true,jobs:false,hud:true};
  function renderBlueprint(animate=false){
    const model=FlareShowcase.blueprint(blueprint),node=$('#creator-blueprint');
    node.dataset.mode=blueprint.mode;for(const key of ['inventory','jobs','hud'])node.dataset[key]=blueprint[key]?'on':'off';
    $('[data-blueprint-geometry]').textContent=model.rule;$('[data-server-modules]').textContent=model.server;$('[data-client-modules]').textContent=model.client;
    $('#blueprint-mode-name').textContent=model.name;$('#blueprint-summary-text').textContent=model.summary;
    setPressed('[data-blueprint-mode]','blueprintMode',blueprint.mode);
    for(const button of all('[data-blueprint-plugin]'))button.setAttribute('aria-pressed',String(blueprint[button.dataset.blueprintPlugin]));

  }
  function selectFeature(name,animate=true){
    if(!features.some(n=>n.dataset.feature===name))return;
    if(name!==activeFeature)settleStateAnimations();
    activeFeature=name;for(const panel of features)panel.hidden=panel.dataset.feature!==name;
    for(const link of all('.feature-nav a')){if(FlareShowcase.featureForHash(link.hash)===name)link.setAttribute('aria-current','true');else link.removeAttribute('aria-current');}
    featureStage.dataset.active=name;paintFeature(name,animate);
  }
  function followHash(focus=false){
    previewFeature=null;storyDirty=false;
    const hash=window.location.hash,name=FlareShowcase.featureForHash(hash);
    if(name){selectFeature(name);const panel=$(`[data-feature="${name}"]`);if(hash.startsWith('#platform-'))storyLinks.find(link=>link.dataset.scrollFeature===name)?.scrollIntoView({block:'center'});if(focus)panel.focus({preventScroll:true});}
  }
  // The reading position owns the scene. Hover and focus offer a temporary visual preview.
  function chooseStoryState(node,animate=true){
    const name=node.dataset.storyFeature,key=node.dataset.storyState;
    const [property,control]=storyChoice[name];
    const changed=choice[property]!==key;
    choice[property]=key;
    if(name!==activeFeature)selectFeature(name,animate);
    else if(changed)paintFeature(name,animate);
    setPressed(`[data-${control}]`,control,key);
  }
  function updateStory(){
    if(previewFeature)return;
    const section=$('#technology').getBoundingClientRect();
    if(section.bottom<=0||section.top>=window.innerHeight)return;
    const anchor=window.innerHeight*(window.innerWidth<900?.78:.48);
    const item=storyItems.find(node=>{const box=node.getBoundingClientRect();return box.top<=anchor&&box.bottom>anchor;});
    if(item?.dataset.storyFeature)chooseStoryState(item);
    else if(item?.dataset.scrollFeature&&item.dataset.scrollFeature!==activeFeature)selectFeature(item.dataset.scrollFeature,true);
  }
  const clearPreview=name=>{if(previewFeature===name)previewFeature=null;storyDirty=true;scheduleHero();};
  for(const link of storyLinks){link.setAttribute('href','#tech-'+link.dataset.scrollFeature);for(const event of ['mouseenter','focus'])link.addEventListener(event,()=>{previewFeature=link.dataset.scrollFeature;selectFeature(previewFeature,true);});for(const event of ['mouseleave','blur'])link.addEventListener(event,()=>clearPreview(link.dataset.scrollFeature));}
  for(const step of storySteps){for(const event of ['mouseenter','focus'])step.addEventListener(event,()=>{previewFeature=step.dataset.storyFeature;chooseStoryState(step);});for(const event of ['mouseleave','blur'])step.addEventListener(event,()=>clearPreview(step.dataset.storyFeature));step.addEventListener('click',()=>{previewFeature=null;storyDirty=false;chooseStoryState(step);});}
  function renderPerspective(animate=false){
    const model=FlareShowcase.perspective(activeRole),focus=$('[data-perspective-focus]');
    if(!focus.querySelector('[data-perspective-photo="player"]'))focus.innerHTML=['player','server','world'].map(role=>{const m=FlareShowcase.perspective(role);return `<div class="scene-frame" data-perspective-photo="${role}"><img src="${m.src}" width="1672" height="941" alt="Original world concept" loading="lazy" decoding="async"></div>`;}).join('')+'<div class="perspective-caption"><strong data-perspective-title></strong><p data-perspective-caption></p></div>';
    for(const frame of focus.querySelectorAll('[data-perspective-photo]'))frame.hidden=frame.dataset.perspectivePhoto!==activeRole;
    focus.querySelector('[data-perspective-title]').textContent=model.title;focus.querySelector('[data-perspective-caption]').textContent=model.caption;
    $('#signal-stage').dataset.view=view;setPressed('[data-signal-view]','signalView',view);setPressed('[data-perspective]','perspective',activeRole);

  }
  const bind=(attr,valid,action)=>{for(const button of all(`[data-${attr}]`))button.addEventListener('click',()=>{const key=button.getAttribute(`data-${attr}`);if(valid.includes(key))action(key);});};
  bind('interest',['near','wide'],key=>{choice.range=key;setPressed('[data-interest]','interest',key);paintFeature('streaming',true)});
  for(const [attr,values,name] of [['sync',['predict','reconcile','smooth','interpolate','hold'],'sync'],['mesh',['a','prepare','blocked','b'],'mesh'],['dimension',['a','b','planned'],'world'],['sdk',['preflight','lifecycle','runtime'],'sdk']])bind(attr,values,key=>{choice[attr]=key;setPressed(`[data-${attr}]`,attr,key);paintFeature(name,true)});
  bind('blueprint-mode',['custom','sandbox'],key=>{blueprint.mode=key;renderBlueprint(true)});
  bind('blueprint-plugin',['inventory','jobs','hud'],key=>{blueprint[key]=!blueprint[key];renderBlueprint(true)});
  bind('signal-view',['cinematic','reading'],key=>{view=key;renderPerspective(true)});
  bind('perspective',['player','server','world'],key=>{activeRole=key;renderPerspective(true)});
  // Native links still own history and scrolling. Reveal a deep-linked panel before default navigation.
  document.addEventListener('click',event=>{
    const link=event.target.closest?.('a[href^="#"]');if(!link)return;
    previewFeature=null;storyDirty=false;
    const name=FlareShowcase.featureForHash(link.hash);if(name)selectFeature(name);
    const menu=link.closest('.mobile-menu');if(menu)menu.open=false;
  });
  window.addEventListener('hashchange',()=>followHash(true));

  // One motion control; a paused or quiet page always retains the same final state.
  function syncMotion(){
    root.classList.toggle('pause-motion',paused);root.classList.toggle('quiet-motion',!!quiet());
    motion.setAttribute('aria-pressed',String(paused||reduceMotion.matches));motion.disabled=reduceMotion.matches;
    motion.textContent=reduceMotion.matches?'Motion reduced':paused?'Resume motion':'Pause motion';
    if(quiet()){heroWorld.style.transform='none';settleStateAnimations();}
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
  function scheduleHero(){if(!heroFrame)heroFrame=window.requestAnimationFrame(()=>{updateHero();if(storyDirty){storyDirty=false;updateStory();}});}
  for(const video of [...films,heroVideo].filter(Boolean)){
    video.muted=true;video.addEventListener('loadeddata',()=>{if(!failed.has(video))video.classList.add('is-ready')});
    video.addEventListener('error',()=>{failed.add(video);video.classList.remove('is-ready');video.pause()});
    video.addEventListener('ended',()=>{completed.add(video);refreshMedia()});
  }
  heroVideo?.addEventListener('loadedmetadata',scheduleHero);heroVideo?.addEventListener('seeked',scheduleHero);
  window.addEventListener('scroll',()=>{previewFeature=null;storyDirty=true;if(window.scrollY>0)hasScrolled=true;scheduleHero()},{passive:true});
  window.addEventListener('resize',()=>{storyDirty=true;scheduleHero()},{passive:true});
  if(typeof window.IntersectionObserver==='function'){
    mediaObserver=new window.IntersectionObserver(entries=>{for(const e of entries){if(e.isIntersecting&&e.intersectionRatio>=.18)visible.add(e.target);else visible.delete(e.target);}refreshMedia();},{threshold:[0,.18]});
    for(const video of films)mediaObserver.observe(video);
    const sceneObserver=new window.IntersectionObserver(entries=>{for(const e of entries)if(e.isIntersecting){e.target.classList.add('scene-entered');sceneObserver.unobserve(e.target);}},{threshold:.1});
    for(const scene of all('.community-photo,.creator-photo'))sceneObserver.observe(scene);
  }
  renderBlueprint();for(const name of ['streaming','sync','mesh','world','sdk'])paintFeature(name,false);renderPerspective();
  selectFeature(FlareShowcase.featureForHash(window.location.hash)||activeFeature);followHash();
  for(const detail of all('.feature-detail'))detail.removeAttribute('open');
  root.classList.add('experience-ready');syncMotion();
  // Load exactly the same saved summary used by the engineering archive; offline previews never fetch.
  const embedded=$('#embedded-status');
  const statusPromise=embedded?Promise.resolve().then(()=>JSON.parse(embedded.textContent)):fetch('./status.json',{cache:'no-store'}).then(response=>{if(!response.ok)throw Error('snapshot');return response.json()});
  statusPromise.then(data=>{const summary=showcaseStatusText(data);if(summary)$('#showcase-status').textContent=summary;}).catch(()=>{});
})();
