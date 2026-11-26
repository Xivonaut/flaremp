document.documentElement.classList.add('js');
const motion=document.querySelector('#motion-toggle');
const reduceMotion=window.matchMedia('(prefers-reduced-motion: reduce)');
function syncMotion(){const paused=document.documentElement.classList.contains('pause-motion');motion.setAttribute('aria-pressed',String(paused));motion.textContent=reduceMotion.matches?'Motion reduced by system':paused?'Resume animation':'Pause animation';motion.disabled=reduceMotion.matches;}
motion.addEventListener('click',()=>{document.documentElement.classList.toggle('pause-motion');syncMotion()});
reduceMotion.addEventListener('change',syncMotion);syncMotion();
// Natural-scroll, frame-coalesced cinematic camera. No scroll interception.
const stage=document.querySelector('#hero-stage'),hero=document.querySelector('#cinematic-hero');
if(stage&&hero&&typeof window.requestAnimationFrame==='function'){
  let pending=false,previous=-1;
  const updateHero=()=>{
    pending=false;
    const rect=stage.getBoundingClientRect(),distance=Math.max(stage.offsetHeight-hero.offsetHeight,hero.offsetHeight*.72,1);
    const paused=reduceMotion.matches||document.documentElement.classList.contains('pause-motion');
    const progress=paused?0:Math.max(0,Math.min(1,-rect.top/distance));
    if(Math.abs(progress-previous)<.001)return;previous=progress;
    const ease=progress*progress*(3-2*progress);
    hero.style.setProperty('--camera-progress',ease.toFixed(4));
    hero.style.setProperty('--camera-zoom',(1+ease*.48).toFixed(4));
    hero.style.setProperty('--foreground-zoom',(1+ease*.7).toFixed(4));
    hero.style.setProperty('--title-alpha',(1-ease*.64).toFixed(4));
    hero.style.setProperty('--chapter-alpha',Math.max(0,(ease-.35)/.65).toFixed(4));
  };
  const scheduleHero=()=>{if(!pending){pending=true;window.requestAnimationFrame(updateHero)}};
  window.addEventListener('scroll',scheduleHero,{passive:true});window.addEventListener('resize',scheduleHero,{passive:true});
  motion.addEventListener('click',scheduleHero);reduceMotion.addEventListener('change',scheduleHero);scheduleHero();
}
const dimension=document.querySelector('#dimension-demo');
// Browser-local architecture walkthrough; it sends no input and reads no server state.
const tickJourney=document.querySelector('#tick-journey');
if(tickJourney){
  const buttons=[...document.querySelectorAll('[data-tick-step]')];
  const descriptions={
    intent:'Local presentation fixture: the client submits bounded sequenced movement axes, never an authoritative position.',
    validate:'Local server fixture: length, version, permissions, finite values, freshness and rate must pass before world mutation.',
    replicate:'Local streaming fixture: dimension and spatial interest select a bounded snapshot for the accepted client view.',
    present:'Local headless client fixture: only accepted authoritative state reaches presentation; no renderer or game integration exists.'
  };
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.tickStep;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;tickJourney.dataset.step=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#tick-caption').textContent=descriptions[key]});
}
// Browser-local creator illustration; never loads packages or executes user code.
const blueprint=document.querySelector('#creator-blueprint');
if(blueprint){
  const modeLabels={reallife:{name:'Reallife',label:'Reallife vision'},sandbox:{name:'Sandbox',label:'Custom sandbox'}},pluginLabels={inventory:'Inventory',jobs:'Jobs',hud:'Custom HUD'};
  const modeButtons=[...document.querySelectorAll('[data-blueprint-mode]')],pluginButtons=[...document.querySelectorAll('[data-blueprint-plugin]')];
  const selection={mode:'reallife',inventory:true,jobs:false,hud:true};
  const updateBlueprint=()=>{
    blueprint.dataset.mode=selection.mode;
    for(const key of Object.keys(pluginLabels))blueprint.dataset[key]=selection[key]?'on':'off';
    for(const button of modeButtons)button.setAttribute('aria-pressed',String(button.dataset.blueprintMode===selection.mode));
    for(const button of pluginButtons)button.setAttribute('aria-pressed',String(selection[button.dataset.blueprintPlugin]===true));
    const server=['inventory','jobs'].filter(key=>selection[key]).map(key=>pluginLabels[key]).join(', ')||'None selected';
    document.querySelector('#blueprint-mode-name').textContent=modeLabels[selection.mode].name;
    document.querySelector('#blueprint-summary-text').textContent=modeLabels[selection.mode].label+' · server: '+server+' · client: '+(selection.hud?pluginLabels.hud:'None selected')+'. Planned example only.';
  };
  for(const button of modeButtons)button.addEventListener('click',()=>{const key=button.dataset.blueprintMode;if(!Object.prototype.hasOwnProperty.call(modeLabels,key))return;selection.mode=key;updateBlueprint()});
  for(const button of pluginButtons)button.addEventListener('click',()=>{const key=button.dataset.blueprintPlugin;if(!Object.prototype.hasOwnProperty.call(pluginLabels,key))return;selection[key]=!selection[key];updateBlueprint()});
  updateBlueprint();
}
// Browser-local Studio illustration; it never reads telemetry or contacts a server.
const inspectorConcept=document.querySelector('#inspector-concept');
if(inspectorConcept){
  const buttons=[...document.querySelectorAll('[data-inspector]')];
  const descriptions={local:'Implemented local precursor: bounded per-resource fixture samples. No history, remote administration or live CPU/RAM/network profiler.',future:'Planned vision: a production profiler would attribute CPU, RAM and network use with bounded overhead. It is not implemented.'};
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.inspector;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;inspectorConcept.dataset.inspectorView=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#inspector-caption').textContent=descriptions[key]});
}
// Website-only diagnostic presentation. It never reads a client or telemetry stream.
const diagnosticsConcept=document.querySelector('#diagnostics-concept');
if(diagnosticsConcept){
  const buttons=[...document.querySelectorAll('[data-diagnostics]')];
  const descriptions={local:'Implemented locally: a grouped terminal report and an opt-in single-line schema 1 JSON report. No graphical client overlay exists.',future:'Planned concept: a native graphical overlay could explain client health after renderer and production acceptance. It is not implemented.'};
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.diagnostics;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;diagnosticsConcept.dataset.view=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#diagnostics-caption').textContent=descriptions[key]});
}
// Browser-local security-boundary illustration; it accepts no input and contacts no server.
const authorityStage=document.querySelector('#authority-stage');
if(authorityStage){
  const buttons=[...document.querySelectorAll('[data-authority]')];
  const descriptions={intent:'Local fixture path: bounded sequenced movement intent passes validation before the server-owned world applies it.',claim:'Rejected by design: a client claim about position, money, inventory, ownership or dimension is not authoritative and must not mutate the world.'};
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.authority;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;authorityStage.dataset.authority=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#authority-caption').textContent=descriptions[key]});
}
// Browser-local read-only entity-table concept; it never queries a client or server.
const entityConsole=document.querySelector('#entity-console');
if(entityConsole){
  const buttons=[...document.querySelectorAll('[data-entity-filter]')];
  const descriptions={all:'Local fixture sample: one copied synthetic remote-player row from the accepted tick-4 client view.',players:'Player filter: the same single synthetic remote-player row remains visible. The own entity is excluded by default.',objects:'Object filter: no matching remote-object row exists in the documented tick-4 sample. No server query is made.'};
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.entityFilter;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;entityConsole.dataset.filter=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#entity-caption').textContent=descriptions[key]});
}
// Browser-local reconnect sequence; no socket, token or external identity is used.
const reconnectStage=document.querySelector('#reconnect-stage');
if(reconnectStage){
  const buttons=[...document.querySelectorAll('[data-reconnect]')];
  const descriptions={connected:'Local fixture: one trusted in-process endpoint is active and bound to its synthetic session.',suspended:'Fail closed: the suspended session cannot submit movement or receive replicas, and dynamic leases are released.',resumed:'Trusted local resume: the old mailbox stays closed; a fresh endpoint begins with a full snapshot and reset presentation state.'};
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.reconnect;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;reconnectStage.dataset.state=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#reconnect-caption').textContent=descriptions[key]});
}
// Browser-local asset-fixture illustration; it opens no socket and loads no asset.
const assetStage=document.querySelector('#asset-stage');
if(assetStage){
  const buttons=[...document.querySelectorAll('[data-asset-stage]')];
  const descriptions={transfer:'Local fixture: aligned 16 KiB chunks may arrive out of order; bounded reservations and explicit cancellation prevent an unbounded transfer queue.',verify:'Local fixture: exact declared length and expected SHA-256 must match before publication. A digest pin is integrity evidence, not publisher authentication or a signature.',cache:'Documented local profile: eight original 512 KiB patterns produced 24 of 24 warm-cache hits across three later passes without the source file. This is not download or production-cache performance.',audit:'Read-only local audit: eight known unique entries were observed as verified, with zero missing or unusable bytes in one sequential profile. It does not scan, repair or grant activation; every later read verifies again.',signature:'Optional local precursor: Ed25519 verifies the exact 714-byte canonical catalog against a separately trusted key and exact operator-pinned identity/revision. Every asset still requires a fresh SHA-256 read; this grants no execution or update authority.'};
  descriptions['cancel-before']='Local cooperative cancellation: before exclusive cache publication starts, the job stops, releases its reservation and slot, and cleans temporary data. Nothing new is published; no automatic retry or OS I/O interruption is implied.';
  descriptions['cancel-after']='Local cooperative cancellation: once verified publication starts, shared verified content is retained while the cancelled loader result is not delivered. A fresh request can use the cache after rechecking content; no native engine activation is involved.';
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.assetStage;if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;assetStage.dataset.stage=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#asset-caption').textContent=descriptions[key]});
}
// Browser-local independent queue scenarios; no asset requests or filesystem work.
const jobStage=document.querySelector('#job-stage');
if(jobStage){
  const buttons=[...document.querySelectorAll('[data-job-state]')];
  const states={
    batch:['ACTIVE · JOB 01','4 MiB / 8 MiB','1 active · 7 queued · 8 / 16 outstanding','BATCH ADMITTED · BOUNDED FIFO','Documented local batch: one active and seven queued jobs reserve 4 MiB of expected content. The queue is bounded to 16 outstanding jobs and 8 MiB, not process memory.'],
    queued:['ACTIVE · JOB 01','3.5 MiB / 8 MiB','1 active · 6 queued · 7 / 16 outstanding','QUEUED JOB REMOVED · SLOT RELEASED','Illustrative cancellation of the last waiting 512 KiB job: it releases its reservation immediately. The active job and other waiting jobs remain.'],
    active:['CANCEL REQUESTED · JOB 01','4 MiB / 8 MiB','1 active · 7 queued · 8 / 16 outstanding','ACTIVE RESERVATION RETAINED','Illustrative cancellation of the active job: the reservation stays occupied until cleanup settles. This is cooperative cancellation, not immediate I/O interruption.'],
    closed:['NO ACTIVE JOB','0 MiB / 8 MiB','0 active · 0 queued · 0 / 16 outstanding','CLOSED · DRAINED','Illustrative final state after close and active cleanup: no new admissions, all reservations released. Close has no guaranteed deadline for stalled I/O.']
  };
  for(const button of buttons)button.addEventListener('click',()=>{
    const key=button.dataset.jobState;if(!Object.prototype.hasOwnProperty.call(states,key))return;
    const state=states[key];jobStage.dataset.state=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));
    ['#job-worker-label','#job-reserved','#job-count','#job-result','#job-caption'].forEach((id,index)=>{document.querySelector(id).textContent=state[index]});
  });
}
// Browser-local demand illustration, independent states for a single synthetic content group.
const demandStage=document.querySelector('#demand-stage');
if(demandStage){
  const buttons=[...document.querySelectorAll('[data-demand-state]')];
  const states={
    shared:['ONE SHARED JOB','4 pending consumers','Independent verified copies','GROUP OPEN','Illustration: four consumers with the same trusted digest share a physical job. Each receives an independent verified copy; delivery reservations are separate from job reservations.'],
    one:['SHARED JOB CONTINUES','3 pending consumers','One consumer cancelled','OTHERS REMAIN','Illustration: cancelling one consumer rejects only that request. The other three still share the underlying job.'],
    last:['CANCELLATION REQUESTED','0 pending consumers','Physical job draining','ADMISSION CLOSED FOR GROUP','Illustration: the last consumer leaves, triggering cooperative cancellation of the physical job. The group remains reserved and cannot accept new consumers until settlement.'],
    settled:['JOB SETTLED','0 pending consumers','Group released','DRAIN COMPLETE','Illustration: after settlement the group is removed. A new demand may be admitted subject to bounds; completed results still require the caller’s current membership check before any future activation.']
  };
  for(const button of buttons)button.addEventListener('click',()=>{
    const key=button.dataset.demandState;if(!Object.prototype.hasOwnProperty.call(states,key))return;
    const state=states[key];demandStage.dataset.state=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));
    ['#demand-group','#demand-count','#demand-delivery','#demand-result','#demand-caption'].forEach((id,index)=>{document.querySelector(id).textContent=state[index]});
  });
}
// Browser-local scene residency: documented reference counts, not live resource telemetry.
const residencyStage=document.querySelector('#residency-stage');
if(residencyStage){
  const buttons=[...document.querySelectorAll('[data-residency-state]')];
  const states={initial:['16 / 64','2 MiB / 8 MiB','Documented local fixture: 16 ready synthetic slots reference four verified contents. The private backing payload totals 2 MiB.'],reuse:['32 / 64','2 MiB / 8 MiB','An additional 16 slots reference the same four resident contents without disk access. Exact current tickets and defensive reads still apply.'],partial:['16 / 64','2 MiB / 8 MiB','Releasing the first 16 slots retains all four contents because other references remain. No referenced content is evicted.'],released:['0 / 64','0 MiB / 8 MiB','The final releases drop the private backing copies and reservations to zero. Disk cache data is not deleted; a later load revalidates it.']};
  for(const button of buttons)button.addEventListener('click',()=>{
    const key=button.dataset.residencyState;if(!Object.prototype.hasOwnProperty.call(states,key))return;
    residencyStage.dataset.state=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));
    ['#residency-count','#residency-bytes','#residency-caption'].forEach((id,index)=>{document.querySelector(id).textContent=states[key][index]});
  });
}
// Browser-local desired-view illustration, independent selections from a documented sequence.
const visibilityStage=document.querySelector('#visibility-stage');
if(visibilityStage){
  const buttons=[...document.querySelectorAll('[data-visibility-state]')];
  const states={one:['32 / 64','VIEW 1 / 4','View 1: 32 desired slots. The local fixture admits work in explicit steps, verifies content and accepts only current membership.'],two:['32 / 64','VIEW 2 / 4','In the documented sequence, view 2 retains 16 previous slots, retires 16 and adds 16. Obsolete completions cannot activate replacement slots.'],three:['32 / 64','VIEW 3 / 4','View 3 shifts by another 16 slots. New starts are ordered by priority and bounded wait age; temporary capacity pressure defers work.'],four:['32 / 64','VIEW 4 / 4','View 4 retains 16 previous slots and adds 16. Failed membership stays failed until it changes; there is no background retry.'],empty:['0 / 64','EMPTY VIEW','The final empty view retires all remaining slots. The recorded local profile ends with zero reservations; no disk deletion or native world state is implied.']};
  for(const button of buttons)button.addEventListener('click',()=>{
    const key=button.dataset.visibilityState;if(!Object.prototype.hasOwnProperty.call(states,key))return;
    visibilityStage.dataset.state=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));
    ['#visibility-count','#visibility-revision','#visibility-caption'].forEach((id,index)=>{document.querySelector(id).textContent=states[key][index]});
  });
}
// Browser-local replay illustration; delivery omissions are deterministic fixture choices, not network injection.
const replayStage=document.querySelector('#replay-stage');
if(replayStage){
  const buttons=[...document.querySelectorAll('[data-replay-mode]')];
  const states={immediate:{caption:'Baseline fixture: each accepted observer snapshot is applied and acknowledged immediately before fresh-world verification.',result:'NONE IN DOCUMENTED BASELINE',detail:'IMMEDIATE ACK · LOCAL FIXTURE'},outage:{caption:'Documented local outage fixture: 6 snapshots are omitted, 34 other ACKs are withheld and one explicit full resync occurs at tick 90. No network is involved.',result:'NONE IN OUTAGE REPLAY',detail:'VIEW RECOVERED · FULL RESYNC'}};
  for(const button of buttons)button.addEventListener('click',()=>{const key=button.dataset.replayMode;if(!Object.prototype.hasOwnProperty.call(states,key))return;replayStage.dataset.mode=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#replay-caption').textContent=states[key].caption;document.querySelector('#replay-result-text').textContent=states[key].result;document.querySelector('#replay-result-detail').textContent=states[key].detail});
}
const dimensionButtons=[...document.querySelectorAll('[data-dimension]')];
for(const button of dimensionButtons){button.addEventListener('click',()=>{const selected=button.dataset.dimension;dimension.dataset.active=selected;for(const candidate of dimensionButtons)candidate.setAttribute('aria-pressed',String(candidate===button));const other=selected==='a'?'B':'A';document.querySelector('#dimension-caption').textContent='Local visibility concept: Dimension '+selected.toUpperCase()+' highlighted. Entities in '+other+' are excluded from '+selected.toUpperCase()+'; separate instance lifecycle remains planned.';})}
const interest=document.querySelector('#interest-demo');
const interestButtons=[...document.querySelectorAll('[data-interest]')];
const positionButtons=[...document.querySelectorAll('button[data-position]')];
const positions={downtown:{label:'Downtown',near:2,wide:5},west:{label:'West district',near:2,wide:3}};
let selectedPosition='downtown',selectedRange='near';
function updateInterest(){
  interest.dataset.range=selectedRange;interest.dataset.position=selectedPosition;
  for(const b of interestButtons)b.setAttribute('aria-pressed',String(b.dataset.interest===selectedRange));
  for(const b of positionButtons)b.setAttribute('aria-pressed',String(b.dataset.position===selectedPosition));
  const p=positions[selectedPosition];document.querySelector('#interest-caption').textContent=p.label+' · Illustration: '+p[selectedRange]+' of 8 entities highlighted. Not a measured game or network result.';
}
for(const button of interestButtons)button.addEventListener('click',()=>{selectedRange=button.dataset.interest;updateInterest()});
for(const button of positionButtons)button.addEventListener('click',()=>{selectedPosition=button.dataset.position;updateInterest()});
function conceptToggle(selector,attr,target,captionId,descriptions){
  const scene=document.querySelector(target),buttons=[...document.querySelectorAll(selector)];
  for(const b of buttons)b.addEventListener('click',()=>{const key=b.dataset[attr];if(!Object.prototype.hasOwnProperty.call(descriptions,key))return;scene.dataset[attr==='sync'?'step':attr==='sdk'?'phase':'owner']=key;for(const candidate of buttons)candidate.setAttribute('aria-pressed',String(candidate===b));document.querySelector(captionId).textContent=descriptions[key]});
}
conceptToggle('[data-sync]','sync','#sync-demo','#sync-caption',{
  predict:'Prediction: the local presentation estimates movement before the next authoritative state arrives.',
  reconcile:'Reconciliation: authoritative state corrects prediction; presentation history remains local.',
  interpolate:'Interpolation: the presentation samples between remote snapshots. This is not game rendering or measured latency.'
});
conceptToggle('[data-mesh]','mesh','#mesh-demo','#mesh-caption',{
  a:'Planned concept: shard A is the single authority. Cross-world handover is not implemented.',
  b:'Planned concept: after a successful handover, shard B alone would be authoritative. No live mesh is implemented.'
});
conceptToggle('[data-sdk]','sdk','#sdk-demo','#sdk-caption',{
  preflight:'Implemented locally: internal TypeScript authoring can generate bounded data-only records; metadata, exact pins and permissions are checked before a plan is returned. Nothing is executed or activated.',
  lifecycle:'Implemented local fixture: start, tick and stop stages use fixed operations, bounded logical work and staged state. This is not a general script engine or public host activation.',
  runtime:'Planned: an isolated public TypeScript runtime, third-party activation and enforceable production permissions are not available.'
});
const versionScene=document.querySelector('#version-demo'),versionButtons=[...document.querySelectorAll('[data-version]')];
const versionChoices={
  match:{main:'1.0.0',dependency:'1.0.0',result:'MATCH · METADATA PLAN',gate:'Built-in fixture catalogue: version 1.0.0 only',caption:'Matching metadata: all three version declarations agree at 1.0.0. The built-in catalogue supports that version; this illustration executes nothing.'},
  conflict:{main:'1.0.0',dependency:'2.0.0',result:'CONFLICT · PLAN REJECTED',gate:'No automatic upgrade or downgrade',caption:'The illustrative dependency requires 2.0.0 but the selected pin is 1.0.0. The documented planner rejects the mismatch before activation.'},
  future:{main:'2.0.0',dependency:'2.0.0',result:'MATCH · METADATA ONLY',gate:'Activation not supported by built-in catalogue',caption:'A coherent future 2.0.0 metadata plan could pass preflight if other checks pass. The built-in catalogue supports only 1.0.0, so activation is not available.'}
};
for(const b of versionButtons)b.addEventListener('click',()=>{const key=b.dataset.version;if(!Object.prototype.hasOwnProperty.call(versionChoices,key))return;const v=versionChoices[key];versionScene.dataset.choice=key;for(const candidate of versionButtons)candidate.setAttribute('aria-pressed',String(candidate===b));for(const node of document.querySelectorAll('.version-main'))node.textContent=v.main;document.querySelector('.version-dependency').textContent=v.dependency;document.querySelector('#version-result').textContent=v.result;document.querySelector('#version-gate-detail').textContent=v.gate;document.querySelector('#version-caption').textContent=v.caption});
const soakStage=document.querySelector('#soak-stage'),soakStory=document.querySelector('#soak-concept'),soakButtons=[...document.querySelectorAll('[data-soak-layout]')];
const soakLayouts={
  distributed:{p99:'9.5 ms',max:'23.891 ms',caption:'Distributed local sample: 600 paced ticks, tick-work P99 upper bound 9.5 ms and zero deadline overruns. The 72-hour gate remains open.'},
  clustered:{p99:'17.7 ms',max:'28.091 ms',caption:'Clustered local sample: 600 paced ticks, tick-work P99 upper bound 17.7 ms and zero deadline overruns. The 72-hour gate remains open.'}
};
for(const button of soakButtons)button.addEventListener('click',()=>{const key=button.dataset.soakLayout;if(!Object.prototype.hasOwnProperty.call(soakLayouts,key))return;const value=soakLayouts[key];soakStory.dataset.layout=key;soakStage.dataset.layout=key;for(const candidate of soakButtons)candidate.setAttribute('aria-pressed',String(candidate===button));document.querySelector('#soak-p99').textContent=value.p99;document.querySelector('#soak-max').textContent=value.max;document.querySelector('#soak-overruns').textContent='0';document.querySelector('#soak-caption').textContent=value.caption});
const status=document.querySelector('#status');function el(tag,txt,cls){const n=document.createElement(tag);if(txt!==undefined)n.textContent=txt;if(cls)n.className=cls;return n}
function benchmarkPanel(data){
  const b=data.localBenchmark;
  if(!b||b.sourceCommit!==data.coreCommit||!Array.isArray(b.modes)||b.modes.length!==2||!b.modes.every(x=>typeof x.name==='string'&&[x.p99Ms,x.maxMs,x.encodedDownstreamBytes].every(v=>Number.isFinite(v)&&v>=0))||b.modes[0].encodedDownstreamBytes<=0||!Number.isFinite(b.p99TargetMs)||b.p99TargetMs<=0)return null;
  const panel=el('article',undefined,'benchmark');panel.append(el('span','Measured locally · synthetic only','badge'),el('h3','Recorded synthetic streaming performance.'),el('p',b.scope,'intro'));
  if(b.measuredCommit&&/^[a-f0-9]{40}$/.test(b.measuredCommit)&&b.measuredCommit!==data.coreCommit){const measured=el('a','Measured on earlier revision '+b.measuredCommit.slice(0,7),'proof-source');measured.href='https://github.com/Xivonaut/flaremp/commit/'+b.measuredCommit;panel.append(measured)}
  const reduction=(1-b.modes[1].encodedDownstreamBytes/b.modes[0].encodedDownstreamBytes)*100;
  if(reduction>=0){panel.append(el('div',reduction.toFixed(1)+'%','peak'),el('p','Less encoded downstream data in this one adaptive run vs eager (not wire throughput).','peak-caption'))}
  const grid=el('div',undefined,'bench-grid');
  const metrics=[{title:'Tick duration · P99',key:'p99Ms',format:v=>v.toFixed(3)+' ms',scale:Math.max(b.p99TargetMs,...b.modes.map(x=>x.p99Ms)),detail:'Local P99 target: <'+b.p99TargetMs+' ms'},{title:'Encoded downstream volume',key:'encodedDownstreamBytes',format:v=>(v/1000000).toFixed(2)+' MB',scale:Math.max(...b.modes.map(x=>x.encodedDownstreamBytes)),detail:'Application-frame bytes; excludes network headers and encryption.'}];
  for(const m of metrics){const col=el('div',undefined,'bench-panel');col.append(el('h4',m.title));for(const [i,mode] of b.modes.entries()){const row=el('div',undefined,'bench-row'), line=el('div',undefined,'bench-line');line.append(el('span',mode.name),el('strong',m.format(mode[m.key])));const track=el('div',undefined,'bench-track'),bar=el('span',undefined,'bench-bar'+(i?' adaptive':''));track.setAttribute('aria-hidden','true');bar.style.width=(mode[m.key]/m.scale*100).toFixed(2)+'%';track.append(bar);row.append(line,track);col.append(row)}col.append(el('p',m.detail,'bench-note'));grid.append(col)}
  panel.append(grid,el('p','Maximum tick durations: '+b.modes.map(x=>x.name+' '+x.maxMs.toFixed(3)+' ms').join(' · '),'bench-note'),el('p',b.limitations,'notice'));const link=el('a','Read the exact-revision performance report');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';panel.append(link);return panel;
}
function checkpointPanel(data){
  const c=data.localCheckpoint;
  if(!c||c.sourceCommit!==data.coreCommit||!Array.isArray([c.copyP99Ms,c.encodeP99Ms,c.restoreP99Ms,c.encodedBytes])||![c.copyP99Ms,c.encodeP99Ms,c.restoreP99Ms,c.encodedBytes].every(v=>Number.isFinite(v)&&v>=0))return null;
  const panel=el('article',undefined,'benchmark checkpoint');panel.append(el('span','Measured locally · synthetic only','badge'),el('h3','Checkpoint work, split into phases.'),el('p',c.scope,'intro'));
  if(c.measuredCommit&&/^[a-f0-9]{40}$/.test(c.measuredCommit)&&c.measuredCommit!==data.coreCommit){const measured=el('a','Measured on earlier revision '+c.measuredCommit.slice(0,7),'proof-source');measured.href='https://github.com/Xivonaut/flaremp/commit/'+c.measuredCommit;panel.append(measured)}
  const grid=el('div',undefined,'checkpoint-metrics');for(const [name,val] of [['World copy P99',c.copyP99Ms],['Encode + CRC P99',c.encodeP99Ms],['Validate + restore P99',c.restoreP99Ms]]){const box=el('div',undefined,'metric');box.append(el('strong',val.toFixed(3)+' ms'),el('span',name));grid.append(box)}panel.append(grid,el('p','Encoded snapshot: '+c.encodedBytes.toLocaleString('en-US')+' bytes. Phase percentiles must not be added.','bench-note'),el('p',c.limitations,'notice'));const links=el('div',undefined,'source-links');for(const [file,label] of [['performance.md','Performance evidence'],['checkpoints.md','Checkpoint documentation']]){const a=el('a',label);a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/'+file;links.append(a)}panel.append(links);return panel;
}
function pacedPanel(data){
  const p=data.pacedBenchmark;
  if(!p||p.sourceCommit!==data.coreCommit||!(/^[a-f0-9]{40}$/).test(p.measuredCommit||'')||!Array.isArray(p.modes)||p.modes.length!==6||!Number.isFinite(p.targetP99Ms)||p.targetP99Ms<=0)return null;
  const layouts=['Clustered','Distributed'],names=['Eager','Adaptive','Adaptive + checkpoints'];
  if(!p.modes.every(m=>layouts.includes(m.layout)&&names.includes(m.name)&&[m.p99Ms,m.maxMs,m.viewP99Ms,m.overruns,m.meanHz,m.bytes].every(v=>Number.isFinite(v)&&v>=0))||layouts.some(l=>names.some(n=>p.modes.filter(m=>m.layout===l&&m.name===n).length!==1)))return null;
  const historical=p.measuredCommit!==data.coreCommit;
  const panel=el('article',undefined,'benchmark paced-panel');panel.append(el('span',(historical?'Historical':'Current')+' local measurement · synthetic only','badge'),el('h3','Paced performance under load.'),el('p',p.scope,'intro'));
  if(historical){const a=el('a','Measured on earlier revision '+p.measuredCommit.slice(0,7),'proof-source');a.href='https://github.com/Xivonaut/flaremp/commit/'+p.measuredCommit;panel.append(a)}
  const group=el('div',undefined,'switcher');group.setAttribute('role','group');group.setAttribute('aria-label','Choose synthetic world layout');const output=el('div',undefined,'paced-modes');output.setAttribute('aria-live','polite');
  const buttons=layouts.map(layout=>{const button=el('button',layout,'control');button.type='button';button.dataset.layout=layout;group.append(button);return button});
  function render(layout){for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.layout===layout));output.replaceChildren();for(const name of names){const m=p.modes.find(x=>x.layout===layout&&x.name===name),card=el('article',undefined,'paced-mode');card.append(el('h4',m.name),el('div',m.p99Ms.toFixed(3)+' ms','main-number'),el('p','Tick work P99 · target <'+p.targetP99Ms+' ms','bench-note'));
      const track=el('div',undefined,'bench-track'),bar=el('span',undefined,'bench-bar'+(name==='Eager'?'':' adaptive'));track.setAttribute('aria-hidden','true');bar.style.width=(Math.min(1,m.p99Ms/p.targetP99Ms)*100).toFixed(2)+'%';track.append(bar);card.append(track);
      for(const [label,value,cls] of [['Max work',m.maxMs.toFixed(3)+' ms'],['Tick-to-view P99',m.viewP99Ms.toFixed(3)+' ms'],['Mean tick rate',m.meanHz.toFixed(3)+' Hz'],['Deadline overruns',String(m.overruns),m.overruns?'deadline':''],['Encoded received',(m.bytes/1000000).toFixed(2)+' MB']]){const line=el('div',undefined,'bench-line');line.append(el('span',label),el('strong',value,cls));card.append(line)}output.append(card)}}
  for(const b of buttons)b.addEventListener('click',()=>render(b.dataset.layout));render(layouts[0]);panel.append(group,output,el('p',p.checkpointOutcome,'bench-note'),el('p',p.limitations,'notice'));const link=el('a','Read the revision-pinned paced test report');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';panel.append(link);return panel;
}
function soakPanel(data){
  const s=data.soakEvidence,hex=/^[a-f0-9]{40}$/;
  if(!s||s.sourceCommit!==data.coreCommit||!hex.test(s.sourceBlob||'')||![s.ticks,s.maxTicks,s.players,s.entities,s.histogramBuckets,s.peakRssKiB].every(v=>Number.isInteger(v)&&v>0)||!Array.isArray(s.layouts)||s.layouts.length!==2||![s.scope,s.outcome,s.pending,s.limitations].every(v=>typeof v==='string'&&v.length>0))return null;
  const names=['Distributed','Clustered'];if(!s.layouts.every(x=>names.includes(x.layout)&&[x.p99UpperMs,x.maxMs,x.overruns,x.upstreamBytes,x.downstreamBytes,x.latestTickMin,x.latestTickMax].every(v=>Number.isFinite(v)&&v>=0))||names.some(name=>s.layouts.filter(x=>x.layout===name).length!==1))return null;
  const panel=el('article',undefined,'benchmark soak-panel');panel.append(el('span','Historical fixed-memory local sample · not a soak','badge'),el('h3','Bound the summary. Keep the gate honest.'),el('p',s.scope,'intro'));
  const grid=el('div',undefined,'soak-evidence-grid');for(const layout of s.layouts){const card=el('article');card.append(el('span',layout.layout,'stamp'),el('strong','≤'+layout.p99UpperMs.toFixed(1)+' ms'),el('small','Tick-work P99 upper bound'),el('b',layout.overruns+' deadline overruns'),el('p','Max '+layout.maxMs.toFixed(3)+' ms · latest tick '+layout.latestTickMin+'–'+layout.latestTickMax));grid.append(card)}
  const facts=el('div',undefined,'checkpoint-metrics');for(const [label,value] of [['Observed ticks / layout',s.ticks.toLocaleString('en-US')],['Summary capacity / layout',s.maxTicks.toLocaleString('en-US')],['Peak combined RSS',(s.peakRssKiB/1024).toFixed(1)+' MiB']]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));facts.append(metric)}
  panel.append(grid,facts,el('p',s.outcome,'bench-note'),el('p','Still pending: '+s.pending,'bench-note'),el('p',s.limitations,'notice'));const link=el('a','Read the exact-revision fixed-memory paced evidence');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';panel.append(link);return panel;
}
function transportPanel(data){
  const t=data.transportEvidence;if(!t||t.sourceCommit!==data.coreCommit||!(/^[a-f0-9]{40}$/).test(t.docsBlob||'')||![t.local,t.pending,t.blocker].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark transport-panel');panel.append(el('span','Current roadmap · local fixture','badge'),el('h3',t.title),el('p','Separate the implemented local foundation from the future authenticated network.','intro'));const states=el('div',undefined,'transport-states');
  for(const [status,title,description] of [['Code present','Local compatibility and framing',t.local],['Planned','Encrypted network adapter',t.pending],['Blocked','Dependency availability',t.blocker]]){const card=el('article');card.append(el('span',status,'badge '+(status==='Code present'?'':'planned')),el('h4',title),el('p',description));states.append(card)}panel.append(states);const a=el('a','Read revision-pinned transport acceptance gates');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/transport.md';panel.append(a);return panel;
}
function signedBundlePanel(data){
  const b=data.signedBundleEvidence,hex=/^[a-f0-9]{40}$/;
  if(!b||b.sourceCommit!==data.coreCommit||!hex.test(b.docsBlob||'')||!hex.test(b.sourceBlob||'')||b.algorithm!=='Ed25519'||b.format!=='FLARE-FIXTURE-LOCK/1'||![b.tests,b.samples,b.files,b.sourceBytes,b.payloadBytes].every(n=>Number.isSafeInteger(n)&&n>0)||![b.p50Ms,b.p95Ms,b.p99Ms].every(n=>Number.isFinite(n)&&n>=0)||b.p50Ms>b.p95Ms||b.p95Ms>b.p99Ms||![b.scope,b.limits].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('section',undefined,'signed-bundle');panel.setAttribute('aria-labelledby','signed-bundle-title');const title=el('h4','Trust the bundle. Check the bytes.');title.id='signed-bundle-title';panel.append(el('span','Optional local fixture · original concept','badge'),title,el('p','Explore the documented two-gate staging rule. These illustrative scenarios perform no signing, file access, installation or activation.'));
  const group=el('div',undefined,'switcher');group.setAttribute('role','group');group.setAttribute('aria-label','Signed fixture staging concept');const stages=el('div',undefined,'bundle-gates');stages.setAttribute('aria-label','Illustrative bundle verification gates');const caption=el('p',undefined,'bundle-caption');caption.setAttribute('aria-live','polite');
  const scenarios=[['valid','Matching pin and content',['Signature and pin match','Canonical bytes match','Private stage allowed'],'Both checks match the independently trusted inputs. The captured original bytes may be staged without replacing prior stages; this is not native activation.'],['pin','Wrong pin or key',['Rejected','Not evaluated','No stage'],'The signature or independently selected pin is not accepted. No source capture or new stage follows.'],['content','Modified fixture content',['Signature and pin match','Rejected','No stage'],'The signed lock is valid, but fresh captured content does not equal the canonical lock. Staging is refused.']];
  const buttons=scenarios.map(([id,label])=>{const button=el('button',label,'control');button.type='button';button.dataset.bundleScenario=id;group.append(button);return button});
  function show(id){const pick=scenarios.find(x=>x[0]===id);if(!pick)return;stages.dataset.scenario=id;for(const button of buttons)button.setAttribute('aria-pressed',String(button.dataset.bundleScenario===id));stages.replaceChildren();for(const [i,label] of ['Trusted signature + pin','Canonical content match','Local staging only'].entries()){const card=el('article',undefined,'bundle-gate');card.append(el('span',label),el('strong',pick[2][i]));card.dataset.result=pick[2][i]==='Rejected'?'reject':pick[2][i]==='Not evaluated'||pick[2][i]==='No stage'?'closed':'pass';stages.append(card)}caption.textContent=pick[3];}
  for(const button of buttons)button.addEventListener('click',()=>show(button.dataset.bundleScenario));show('valid');
  const facts=el('div',undefined,'host-profile-grid');for(const [label,val] of [['Historical local samples',String(b.samples)],['Historical verification P99',b.p99Ms.toFixed(3)+' ms'],['Original source size',b.sourceBytes+' bytes / '+b.files+' files']]){const m=el('div',undefined,'metric');m.append(el('strong',val),el('span',label));facts.append(m)}
  const links=el('div',undefined,'source-links');for(const [file,label] of [['sdk.md','Read exact-revision signed fixture contract'],['performance.md','Read local verification profile']]){const a=el('a',label);a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/'+file;links.append(a)}panel.append(group,stages,caption,facts,el('p',b.scope,'bench-note'),el('p',b.limits,'notice'),links);return panel;
}
function signedRevisionPanel(data){
  const r=data.signedRevisionEvidence,hex=/^[a-f0-9]{40}$/;
  if(!r||r.sourceCommit!==data.coreCommit||!hex.test(r.docsBlob||'')||!hex.test(r.sourceBlob||'')||![r.tests,r.maxStages,r.stages,r.promotedRevision,r.rollbackRevision,r.highestPromoted,r.auditEvents].every(n=>Number.isSafeInteger(n)&&n>0)||r.stages>r.maxStages||r.rollbackRevision>=r.promotedRevision||r.highestPromoted!==r.promotedRevision||r.auditEvents>3*r.stages||!Number.isFinite(r.rollbackMs)||r.rollbackMs<0||![r.scope,r.limits].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('section',undefined,'signed-bundle revision-story');panel.setAttribute('aria-labelledby','revision-story-title');const title=el('h4','Prepare. Select. Roll back.');title.id='revision-story-title';panel.append(el('span','Local signed revision selection · concept','badge'),title,el('p','Explore independent states of an original two-revision fixture. Selection remains separate from a running process; the controls do not launch or modify anything.'));
  const group=el('div',undefined,'switcher');group.setAttribute('role','group');group.setAttribute('aria-label','Local signed revision selection concept');const stages=el('div',undefined,'revision-states');const caption=el('p',undefined,'revision-caption');caption.setAttribute('aria-live','polite');
  const a=r.rollbackRevision,b=r.promotedRevision,scenarios=[['prepare','Prepare candidate',[a,b,a],'Candidate '+b+' is staged separately; the current selection stays on revision '+a+'.'],['promote','Promote candidate',[b,null,b],'After exact candidate identity and revalidation, revision '+b+' becomes current. The former selection is the one previous rollback target.'],['reject','Reject corrupt candidate',[a,b,a],'Revalidation rejects the corrupt candidate; the prior selection and highest promoted revision stay unchanged.'],['rollback','Rollback selection',[a,null,b],'After explicit guarded revalidation of the previous stage, selection returns to revision '+a+'. Highest promoted revision remains '+b+'; a future candidate must exceed it. No running service is restarted.']];
  const buttons=scenarios.map(([id,label])=>{const button=el('button',label,'control');button.type='button';button.dataset.revisionScenario=id;group.append(button);return button});
  function show(id){const pick=scenarios.find(x=>x[0]===id);if(!pick)return;stages.dataset.scenario=id;for(const button of buttons)button.setAttribute('aria-pressed',String(button.dataset.revisionScenario===id));stages.replaceChildren();for(const [i,label] of ['Selected revision','Prepared candidate','Highest promoted'].entries()){const card=el('article',undefined,'revision-state');card.dataset.result=i===1&&id==='reject'?'reject':i===1&&pick[2][i]===null?'closed':'active';card.append(el('span',label),el('strong',pick[2][i]===null?'None':'R'+pick[2][i]));stages.append(card)}caption.textContent=pick[3];}
  for(const button of buttons)button.addEventListener('click',()=>show(button.dataset.revisionScenario));show('prepare');
  const facts=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Retained stages / supported maximum',r.stages+' / '+r.maxStages],['Successful audit events',String(r.auditEvents)],['Historical selection rollback · one sample',r.rollbackMs.toFixed(3)+' ms']]){const m=el('div',undefined,'metric');m.append(el('strong',value),el('span',label));facts.append(m)}
  const link=el('a','Read exact-revision selection contract');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/sdk.md';panel.append(group,stages,caption,facts,el('p',r.scope,'bench-note'),el('p',r.limits,'notice'),link);return panel;
}
function signedCheckpointPanel(data){
  const c=data.signedCheckpointEvidence,hex=/^[a-f0-9]{40}$/;
  if(!c||c.sourceCommit!==data.coreCommit||!hex.test(c.docsBlob||'')||!hex.test(c.sourceBlob||'')||c.format!==1||c.maxBytes!==8192||![c.tests,c.bytes,c.stages,c.restoredRevision,c.rollbackRevision,c.highestPromoted,c.auditEvents].every(n=>Number.isSafeInteger(n)&&n>0)||c.bytes>c.maxBytes||c.stages!==2||c.rollbackRevision>=c.restoredRevision||c.highestPromoted!==c.restoredRevision||c.auditEvents>3*c.stages||![c.saveMs,c.restoreMs,c.rollbackMs].every(n=>Number.isFinite(n)&&n>=0)||![c.scope,c.limits].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('section',undefined,'signed-bundle checkpoint-story');panel.setAttribute('aria-labelledby','checkpoint-story-title');const title=el('h4','Preserve the selection. Restore the trust.');title.id='checkpoint-story-title';panel.append(el('span','Manual local checkpoint · original concept','badge'),title,el('p','Explore a settled two-revision fixture. A saved checkpoint is not its own proof of trust. These independent browser-local states do not read, write, sign or restore any files.'));
  const group=el('div',undefined,'switcher');group.setAttribute('role','group');group.setAttribute('aria-label','Manual signed revision checkpoint concept');const scene=el('div',undefined,'checkpoint-scene');scene.setAttribute('aria-label','Illustrative checkpoint, independent trust pin and resulting selection');const caption=el('p',undefined,'checkpoint-caption');caption.setAttribute('aria-live','polite');
  const high='R'+c.highestPromoted,prior='R'+c.rollbackRevision,restored='R'+c.restoredRevision;
  const scenarios=[['save','Save settled state',['Saved '+c.bytes+' bytes','Retained separately','Current '+restored],['pass','pass','hold'],'The local operator manually saves a settled checkpoint; the stage budget and current revision are recorded. A separately retained digest is required for future restore.'],['restore','Restore with matching pin',['Exact checkpoint','Pin matches','Restored '+restored],['pass','pass','pass'],'After the old owner stops, a matching independently retained pin and revalidated signed stages allow a fresh local owner. The highest promoted revision stays '+high+'.'],['refuse','Reject stale checkpoint',['Older checkpoint','Pin mismatch','No new owner'],['hold','reject','closed'],'The older checkpoint does not match the latest independently retained pin. Restore is refused; no new selection is produced.'],['rollback','Select previous after restore',['Restored checkpoint','Stages reverified','Selected '+prior],['pass','pass','pass'],'After a valid restore, explicit guarded rollback selects '+prior+'. The highest promoted revision remains '+high+' and the stage budget carries forward. No running service is restarted.']];
  const buttons=scenarios.map(([id,label])=>{const b=el('button',label,'control');b.type='button';b.dataset.checkpointScenario=id;group.append(b);return b});
  function show(id){const state=scenarios.find(x=>x[0]===id);if(!state)return;scene.dataset.scenario=id;for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.checkpointScenario===id));scene.replaceChildren();for(const [i,label] of ['Settled file','Independent trust','Local selection'].entries()){const card=el('article',undefined,'checkpoint-node');card.dataset.result=state[3][i];const symbol=el('span',['◇','◎','◈'][i],'checkpoint-symbol');symbol.setAttribute('aria-hidden','true');card.append(symbol,el('span',label),el('strong',state[2][i]));scene.append(card)}caption.textContent=state[4];}
  for(const b of buttons)b.addEventListener('click',()=>show(b.dataset.checkpointScenario));show('save');
  const facts=el('div',undefined,'host-profile-grid');for(const [label,val] of [['Checkpoint / byte bound',c.bytes+' / '+c.maxBytes],['Save · one sample',c.saveMs.toFixed(3)+' ms'],['Restore · one sample',c.restoreMs.toFixed(3)+' ms'],['Selection rollback · one sample',c.rollbackMs.toFixed(3)+' ms']]){const m=el('div',undefined,'metric');m.append(el('strong',val),el('span',label));facts.append(m)}
  const links=el('div',undefined,'source-links');for(const [file,label] of [['sdk.md','Read exact-revision checkpoint contract'],['performance.md','Read retained local profile']]){const a=el('a',label);a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/'+file;links.append(a)}panel.append(group,scene,caption,facts,el('p',c.scope,'bench-note'),el('p',c.limits,'notice'),links);return panel;
}
function resourcePanel(data){
  const r=data.resourceEvidence;if(!r||r.sourceCommit!==data.coreCommit||!(/^[a-f0-9]{40}$/).test(r.docsBlob||'')||!Array.isArray(r.order)||r.order.length===0||r.order.length>64||!r.order.every(x=>typeof x==='string')||!r.declaredBudget||![r.declaredBudget.cpuUsPerTick,r.declaredBudget.memoryKiB,r.declaredBudget.eventsPerTick].every(x=>Number.isInteger(x)&&x>=0)||![r.scope,r.local,r.pending,r.limits].every(x=>typeof x==='string'))return null;
  const panel=el('article',undefined,'benchmark resource-panel');panel.append(el('span','Current local preflight · not a runtime','badge'),el('h3','Plan resource dependencies before activation.'),el('p',r.scope,'intro'),el('p',r.local));
  const order=el('ol',undefined,'plan-order');order.setAttribute('aria-label','Documented fixture dependency order');for(const item of r.order)order.append(el('li',item));panel.append(order,el('p','Declared planning budgets, not measured usage','declared'));
  const grid=el('div',undefined,'checkpoint-metrics');for(const [label,val] of [['CPU µs per tick',r.declaredBudget.cpuUsPerTick],['Memory KiB',r.declaredBudget.memoryKiB],['Events per tick',r.declaredBudget.eventsPerTick]]){const m=el('div',undefined,'metric');m.append(el('strong',val.toLocaleString('en-US')),el('span',label));grid.append(m)}panel.append(grid,el('p',r.limits,'notice'),el('p','Pending: '+r.pending,'bench-note'));const a=el('a','Read exact-revision resource preflight contract');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/resources.md';panel.append(a);const signed=signedBundlePanel(data);if(signed)panel.append(signed);const revision=signedRevisionPanel(data);if(revision)panel.append(revision);const checkpoint=signedCheckpointPanel(data);if(checkpoint)panel.append(checkpoint);return panel;
}
function resourceInspectorPanel(data){
  const r=data.resourceInspectorEvidence,hex=/^[a-f0-9]{40}$/;
  if(!r||r.sourceCommit!==data.coreCommit||!hex.test(r.sourceBlob||'')||!hex.test(r.measuredCommit||'')||!Array.isArray(r.profiles)||r.profiles.length!==4||!Array.isArray(r.resources)||r.resources.length===0||r.resources.length>64||![r.scope,r.limitations].every(x=>typeof x==='string'&&x.length>0))return null;
  const layouts=['Distributed','Clustered'],states=['Off','On'];
  if(!r.profiles.every(x=>layouts.includes(x.layout)&&states.includes(x.inspector)&&[x.p99Ms,x.maxMs].every(v=>Number.isFinite(v)&&v>=0))||layouts.some(layout=>states.some(state=>r.profiles.filter(x=>x.layout===layout&&x.inspector===state).length!==1)))return null;
  if(!r.resources.every(x=>typeof x.id==='string'&&x.id.length>0&&[x.logicalBytes,x.distributedP99Us,x.clusteredP99Us,x.operations,x.outputs].every(v=>Number.isFinite(v)&&v>=0)))return null;
  const panel=el('article',undefined,'benchmark inspector-panel');panel.append(el('span','Historical local samples · opt-in fixture','badge'),el('h3','Inspect bounded resource samples.'),el('p',r.scope,'intro'));
  const resourceGrid=el('div',undefined,'inspector-evidence-grid');
  for(const item of r.resources){const card=el('article');card.append(el('h4',item.id),el('strong',item.clusteredP99Us.toFixed(3)+' µs','main-number'),el('p','Clustered elapsed P99 · local wall time','bench-note'));for(const [label,value] of [['Logical bytes',item.logicalBytes.toLocaleString('en-US')],['Completed operations',item.operations.toLocaleString('en-US')],['Committed outputs',item.outputs.toLocaleString('en-US')]]){const line=el('div',undefined,'bench-line');line.append(el('span',label),el('strong',value));card.append(line)}resourceGrid.append(card)}
  const profileGrid=el('div',undefined,'host-profile-grid');for(const layout of layouts){const off=r.profiles.find(x=>x.layout===layout&&x.inspector==='Off'),on=r.profiles.find(x=>x.layout===layout&&x.inspector==='On'),metric=el('div',undefined,'metric');metric.append(el('strong',off.p99Ms.toFixed(3)+' / '+on.p99Ms.toFixed(3)+' ms'),el('span',layout+' P99 · inspector off / on'));profileGrid.append(metric)}
  panel.append(resourceGrid,profileGrid,el('p',r.limitations,'notice'));const link=el('a','Read the exact-revision local inspector evidence');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';panel.append(link);return panel;
}
function framedAssetPanel(data){
  const f=data.assetEvidence?.framing;
  if(!f||![f.tests,f.assets,f.assetBytes,f.chunkBytes,f.uniqueFrames,f.payloadBytes,f.uniqueEncodedBytes,f.envelopeBytes,f.deliveredEncodedBytes,f.omissions,f.duplicates,f.explicitRetries,f.verifiedAssets,f.samples].every(n=>Number.isSafeInteger(n)&&n>0)||f.assetBytes/f.chunkBytes!==32||f.payloadBytes!==f.assets*f.assetBytes||f.uniqueFrames!==f.payloadBytes/f.chunkBytes||f.uniqueEncodedBytes!==f.payloadBytes+f.envelopeBytes||f.deliveredEncodedBytes<=f.uniqueEncodedBytes||f.omissions!==f.assets||f.duplicates!==f.assets||f.explicitRetries!==f.omissions||f.verifiedAssets!==f.assets||f.samples!==f.assets||f.finalReservedBytes!==0||![f.p50Ms,f.p95Ms,f.p99Ms].every(n=>Number.isFinite(n)&&n>=0)||f.p50Ms>f.p95Ms||f.p95Ms>f.p99Ms||![f.scope,f.limitations].every(n=>typeof n==='string'&&n.length>0))return null;
  const panel=el('section',undefined,'signed-bundle framed-story');panel.setAttribute('aria-labelledby','framed-story-title');const title=el('h4','Out of order. Still in control.');title.id='framed-story-title';panel.append(el('span','Local framed asset fixture · original concept','badge'),title,el('p','Explore one illustrative 512 KiB original asset as 32 equal chunks. The missing tile is a handpicked example, not a recording of a real transfer. No files, packets or network requests are produced by these controls.'));
  const group=el('div',undefined,'switcher');group.setAttribute('role','group');group.setAttribute('aria-label','Framed local asset concept');const scene=el('div',undefined,'framed-scene');const tiles=el('div',undefined,'framed-tiles');tiles.setAttribute('aria-hidden','true');const result=el('div',undefined,'framed-result');const status=el('strong'),caption=el('p',undefined,'framed-caption');caption.setAttribute('aria-live','polite');scene.append(tiles,result);result.append(el('span','Illustrative receiver'),status);
  const scenarios=[['gap','Reordered with gap',31,'Incomplete','31 of 32 distinct chunks are present in this illustration. The final content check cannot complete while the explicit omission remains.'],['duplicate','Duplicate arrives',31,'Still incomplete','The matching duplicate does not add new coverage. 31 of 32 distinct chunks remain; the gap still prevents a complete result.'],['retry','Explicit retry',32,'Ready to verify','The local caller explicitly supplies the missing chunk. All 32 are present, but complete coverage alone is not verified content.'],['verified','Verify complete asset',32,'Verified','All 32 chunks are present and the expected length and digest match in this illustrative successful state. No native activation or actual network transfer occurs.']];
  const buttons=scenarios.map(([id,label])=>{const b=el('button',label,'control');b.type='button';b.dataset.framedScenario=id;group.append(b);return b});
  function show(id){const s=scenarios.find(x=>x[0]===id);if(!s)return;scene.dataset.scenario=id;for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.framedScenario===id));tiles.replaceChildren();for(let i=1;i<=32;i++){const cell=el('span',String(i).padStart(2,'0'),'framed-tile');cell.dataset.state=s[2]===31&&i===16?'gap':id==='duplicate'&&i===24?'duplicate':id==='retry'&&i===16?'retried':id==='verified'?'verified':'received';tiles.append(cell)}status.textContent=s[3];caption.textContent=s[4];}
  for(const b of buttons)b.addEventListener('click',()=>show(b.dataset.framedScenario));show('gap');
  const metrics=el('div',undefined,'host-profile-grid');for(const [label,val] of [['Historical unique local frames',f.uniqueFrames],['Unique envelope overhead',f.envelopeBytes.toLocaleString('en-US')+' bytes'],['Total encoded bytes incl. duplicates',f.deliveredEncodedBytes.toLocaleString('en-US')],['Verified original assets',f.verifiedAssets+' / '+f.assets],['Historical per-asset P99 · '+f.samples+' samples',f.p99Ms.toFixed(3)+' ms']]){const m=el('div',undefined,'metric');m.append(el('strong',String(val)),el('span',label));metrics.append(m)}
  panel.append(group,scene,caption,metrics,el('p',f.scope,'bench-note'),el('p',f.limitations,'notice'));return panel;
}
function assetBatchPanel(data){
  const f=data.assetEvidence?.batch;
  if(!f||![f.tests,f.assets,f.assetBytes,f.concurrentTransfers,f.firstAttemptFrames,f.omittedFrames,f.recoveredFrames,f.batches,f.generatedBytes,f.omittedBytes,f.deliveredBytes,f.observedBatchMaxBytes,f.configuredBatchCapBytes,f.supportedBatchMaxBytes,f.peakReservedPayloadBytes,f.verifiedAssets].every(n=>Number.isSafeInteger(n)&&n>0)||f.concurrentTransfers!==4||f.assets!==2*f.concurrentTransfers||f.firstAttemptFrames!==f.assets*f.assetBytes/data.assetEvidence.chunkBytes||f.omittedFrames>=f.firstAttemptFrames||f.recoveredFrames!==f.omittedFrames||f.generatedBytes!==f.deliveredBytes+f.omittedBytes||f.observedBatchMaxBytes>f.configuredBatchCapBytes||f.configuredBatchCapBytes>f.supportedBatchMaxBytes||f.peakReservedPayloadBytes!==f.concurrentTransfers*f.assetBytes||f.finalReservedBytes!==0||f.verifiedAssets!==f.assets||!Array.isArray(f.runs)||f.runs.length!==2||!f.runs.every(r=>[r.p50Ms,r.p95Ms,r.p99Ms].every(n=>Number.isFinite(n)&&n>=0)&&r.p50Ms<=r.p95Ms&&r.p95Ms<=r.p99Ms)||![f.scope,f.limitations].every(n=>typeof n==='string'&&n.length>0))return null;
  const panel=el('section',undefined,'signed-bundle batch-story');panel.setAttribute('aria-labelledby','batch-story-title');const title=el('h4','Every byte has a budget.');title.id='batch-story-title';panel.append(el('span','Local batch fixture · original concept','badge'),title,el('p','Explore the aggregate counts of two local transfer groups. The illuminated lanes illustrate four-way concurrency, not a live queue. No network calls, file reads or retransmissions occur on this page.'));
  const group=el('div',undefined,'switcher');group.setAttribute('role','group');group.setAttribute('aria-label','Budgeted asset batch concept');const scene=el('div',undefined,'batch-scene');const lanes=el('div',undefined,'batch-lanes');lanes.setAttribute('aria-hidden','true');for(let i=1;i<=4;i++){const lane=el('div',undefined,'batch-lane');lane.append(el('span','Lane '+i),el('i'));lanes.append(lane)}
  const readout=el('div',undefined,'batch-readout'),coverage=el('strong',undefined,'batch-coverage'),bar=el('div',undefined,'batch-progress'),fill=el('i');bar.setAttribute('aria-hidden','true');bar.append(fill);const result=el('strong',undefined,'batch-result');readout.append(el('span','Aggregate distinct coverage'),coverage,bar,result);scene.append(lanes,readout);const caption=el('p',undefined,'batch-caption');caption.setAttribute('aria-live','polite');
  const total=f.firstAttemptFrames,missing=f.omittedFrames,scenarios=[['plan','Budgeted start',0,'Waiting for data','The local caller selects bounded data batches. The observed four simultaneous transfers are a fixture result, not a production limit.'],['omit','First pass with omissions',total-missing,'Missing '+missing,'The documented first pass intentionally omits '+missing+' of '+total+' chunks ('+(100*missing/total).toFixed(3)+'%). This is deliberate local omission, not measured packet loss.'],['recover','Recover missing chunks',total,'Complete coverage','The caller explicitly chooses to supply the '+f.recoveredFrames+' remaining chunks. Complete coverage alone is not content verification.'],['verify','Verify and release',total,'Verified '+f.verifiedAssets+' / '+f.assets,'All eight original assets matched their expected bytes and the local receiver reservations returned to zero. No native activation follows.']];
  const buttons=scenarios.map(([id,label])=>{const b=el('button',label,'control');b.type='button';b.dataset.batchScenario=id;group.append(b);return b});
  function show(id){const s=scenarios.find(x=>x[0]===id);if(!s)return;scene.dataset.scenario=id;for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.batchScenario===id));coverage.textContent=s[2]+' / '+total;fill.style.width=(100*s[2]/total)+'%';result.textContent=s[3];caption.textContent=s[4];}
  for(const b of buttons)b.addEventListener('click',()=>show(b.dataset.batchScenario));show('plan');
  const budget=el('div',undefined,'batch-budget');const budgetBar=el('div',undefined,'batch-progress');budgetBar.setAttribute('aria-hidden','true');const budgetFill=el('i');budgetFill.style.width=(100*f.observedBatchMaxBytes/f.configuredBatchCapBytes)+'%';budgetBar.append(budgetFill);budget.append(el('span','Observed maximum / configured cap · local bytes'),el('strong',f.observedBatchMaxBytes.toLocaleString('en-US')+' / '+f.configuredBatchCapBytes.toLocaleString('en-US')),budgetBar);
  const metrics=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Local batches per run',f.batches],['Encoded bytes delivered',f.deliveredBytes.toLocaleString('en-US')],['Peak receiver payload reservation',f.peakReservedPayloadBytes/1048576+' MiB'],['Final reservations',f.finalReservedBytes],['Local P99 · runs 1 / 2',f.runs.map(r=>r.p99Ms.toFixed(3)).join(' / ')+' ms']]){const m=el('div',undefined,'metric');m.append(el('strong',String(value)),el('span',label));metrics.append(m)}panel.append(group,scene,caption,budget,metrics,el('p',f.scope,'bench-note'),el('p',f.limitations,'notice'));return panel;
}
function assetPanel(data){
  const a=data.assetEvidence,hex=/^[a-f0-9]{40}$/;
  const audit=a?.audit,signature=a?.signature,cancellation=a?.cancellation;
  if(!a||a.sourceCommit!==data.coreCommit||!hex.test(a.docsBlob||'')||!hex.test(a.sourceBlob||'')||![a.chunkBytes,a.catalogMaxBytes,a.profileAssets,a.profileBytes,a.warmHits,a.warmPasses].every(v=>Number.isInteger(v)&&v>0)||!Array.isArray(a.stages)||a.stages.length!==7||!a.stages.every(x=>typeof x==='string'&&x.length>0)||![a.scope,a.local,a.pending,a.limitations].every(x=>typeof x==='string'&&x.length>0)||!audit||![audit.profileAssets,audit.verifiedAssets,audit.verifiedBytes].every(v=>Number.isInteger(v)&&v>0)||![audit.missingAssets,audit.unusableAssets].every(v=>Number.isInteger(v)&&v>=0)||!Number.isFinite(audit.elapsedMs)||audit.elapsedMs<=0||typeof audit.scope!=='string'||!signature||signature.algorithm!=='Ed25519'||signature.format!=='FLARE-ASSET-CATALOG/1'||![signature.canonicalBytes,signature.profileAssets,signature.verificationSamples].every(v=>Number.isInteger(v)&&v>0)||!Number.isFinite(signature.p99Ms)||signature.p99Ms<=0||typeof signature.scope!=='string'||signature.scope.length===0||!cancellation||!Number.isInteger(cancellation.tests)||cancellation.tests<=0||![cancellation.beforeCommit,cancellation.afterCommit,cancellation.limitations].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark asset-panel');panel.append(el('span','Current local Node fixture · original bytes','badge'),el('h3','Verify content before it reaches the cache.'),el('p',a.scope,'intro'));
  const batch=assetBatchPanel(data);if(batch)panel.append(batch);const framing=framedAssetPanel(data);if(framing)panel.append(framing);
  const stages=el('div',undefined,'asset-evidence-grid');for(const [index,stage] of a.stages.entries()){const card=el('article');card.append(el('span','0'+(index+1)),el('strong',stage));stages.append(card)}
  const facts=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Fixed chunk size',(a.chunkBytes/1024)+' KiB'],['Selected catalog bound',(a.catalogMaxBytes/1048576)+' MiB'],['Warm-cache fixture',a.warmHits+' / '+a.warmHits+' hits'],['Read-only audit',audit.verifiedAssets+' / '+audit.profileAssets+' verified'],['Signed catalog',signature.algorithm]]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));facts.append(metric)}
  const cancel=el('div',undefined,'asset-cancel-evidence');cancel.append(el('h4',cancellation.tests+' local cancellation tests'),el('p',cancellation.beforeCommit),el('p',cancellation.afterCommit),el('p',cancellation.limitations,'notice'));
  const jobs=a.jobs;
  if(jobs&&[jobs.tests,jobs.maxOutstanding,jobs.maxReservedBytes,jobs.maxActive,jobs.batchJobs,jobs.batchReservedBytes].every(v=>Number.isInteger(v)&&v>0)&&jobs.maxActive===1&&jobs.batchQueued===jobs.batchJobs-1&&jobs.batchJobs<=jobs.maxOutstanding&&jobs.batchReservedBytes<=jobs.maxReservedBytes&&jobs.coldCompleted===jobs.batchJobs&&jobs.warmCompleted===jobs.batchJobs&&[jobs.finalActive,jobs.finalQueued,jobs.finalReservedBytes].every(v=>v===0)&&[jobs.scope,jobs.limitations].every(v=>typeof v==='string'&&v.length>0)){
    const queue=el('div',undefined,'asset-job-evidence');queue.append(el('h4',jobs.tests+' local bounded queue tests'),el('p',jobs.maxActive+' active · '+jobs.maxOutstanding+' outstanding maximum · '+jobs.maxReservedBytes/1048576+' MiB expected content bound'),el('p',jobs.batchJobs+' cold / '+jobs.warmCompleted+' warm completions · '+jobs.batchQueued+' initially queued · '+jobs.batchReservedBytes/1048576+' MiB reserved · final drain: 0'),el('p',jobs.scope),el('p',jobs.limitations,'notice'));panel.append(queue);
  }
  const demand=a.demand;
  if(demand&&[demand.tests,demand.maxConsumers,demand.maxGroups,demand.maxDeliveryBytes,demand.batchConsumers,demand.batchGroups,demand.assetBytes,demand.batchDeliveryBytes,demand.batchJobBytes].every(v=>Number.isInteger(v)&&v>0)&&demand.batchConsumers<=demand.maxConsumers&&demand.batchGroups<=demand.maxGroups&&demand.batchGroups<=demand.batchConsumers&&demand.batchDeliveryBytes===demand.batchConsumers*demand.assetBytes&&demand.batchJobBytes===demand.batchGroups*demand.assetBytes&&demand.batchDeliveryBytes<=demand.maxDeliveryBytes&&demand.coldCompleted===demand.batchConsumers&&demand.warmCompleted===demand.batchConsumers&&[demand.finalConsumers,demand.finalGroups,demand.finalReservedBytes].every(v=>v===0)&&[demand.scope,demand.limitations].every(v=>typeof v==='string'&&v.length>0)){
    const block=el('div',undefined,'asset-job-evidence demand-evidence');block.append(el('h4',demand.tests+' local shared-demand tests'),el('p',demand.batchConsumers+' consumers · '+demand.batchGroups+' physical job groups · '+demand.coldCompleted+' cold / '+demand.warmCompleted+' warm verified copies'),el('p',demand.batchDeliveryBytes/1048576+' MiB expected delivery copies · '+demand.batchJobBytes/1048576+' MiB expected job content · final reservations: 0'),el('p','Bounds: '+demand.maxConsumers+' consumers · '+demand.maxGroups+' groups · '+demand.maxDeliveryBytes/1048576+' MiB delivery copies'),el('p',demand.scope),el('p',demand.limitations,'notice'));panel.append(block);
  }
  const r=a.residency;
  if(r&&[r.tests,r.maxSlots,r.maxUniqueBytes,r.initialSlots,r.additionalSlots,r.readySlots,r.uniqueContents,r.assetBytes,r.retainedBytes].every(v=>Number.isSafeInteger(v)&&v>0)&&r.readySlots===r.initialSlots+r.additionalSlots&&r.readySlots<=r.maxSlots&&r.uniqueContents<=r.initialSlots&&r.retainedBytes===r.uniqueContents*r.assetBytes&&r.retainedBytes<=r.maxUniqueBytes&&r.afterPartialReleaseBytes===r.retainedBytes&&r.finalBytes===0&&[r.scope,r.limitations].every(v=>typeof v==='string'&&v.length>0)){
    const block=el('div',undefined,'asset-job-evidence residency-evidence');block.append(el('h4',r.tests+' local residency tests'),el('p',r.readySlots+' ready synthetic slots · '+r.uniqueContents+' unique contents · '+r.retainedBytes/1048576+' MiB retained logical payload'),el('p','After partial release: '+r.afterPartialReleaseBytes/1048576+' MiB · final release: 0 MiB'),el('p','Bounds: '+r.maxSlots+' slots · '+r.maxUniqueBytes/1048576+' MiB unique content'),el('p',r.scope),el('p',r.limitations,'notice'));panel.append(block);
  }
  const v=a.visibility;
  if(v&&[v.tests,v.maxSlots,v.maxStepStarts,v.views,v.slotsPerView,v.retainedPerTransition,v.starts,v.retirements,v.steps,v.profileStepMax,v.uniqueAssets,v.assetBytes,v.peakLogicalBytes].every(n=>Number.isSafeInteger(n)&&n>0)&&v.slotsPerView<=v.maxSlots&&v.retainedPerTransition<v.slotsPerView&&v.starts===v.slotsPerView+(v.views-1)*(v.slotsPerView-v.retainedPerTransition)&&v.retirements===v.starts&&v.profileStepMax<=v.maxStepStarts&&v.starts<=v.steps*v.profileStepMax&&v.peakLogicalBytes===v.uniqueAssets*v.assetBytes&&v.finalReservedBytes===0&&[v.scope,v.limitations].every(n=>typeof n==='string'&&n.length>0)){
    const block=el('div',undefined,'asset-job-evidence visibility-evidence');block.append(el('h4',v.tests+' local visibility tests'),el('p',v.views+' complete views · '+v.slotsPerView+' slots per view · '+v.retainedPerTransition+' retained per transition'),el('p',v.starts+' starts / '+v.retirements+' retirements · '+v.steps+' explicit steps · maximum '+v.profileStepMax+' starts per observed step'),el('p',v.peakLogicalBytes/1048576+' MiB peak logical resident payload · final reservations: 0'),el('p','Bounds: '+v.maxSlots+' desired slots · up to '+v.maxStepStarts+' starts per explicit step'),el('p',v.scope),el('p',v.limitations,'notice'));panel.append(block);
  }
  panel.append(stages,facts,el('p',a.local,'bench-note'),el('p',audit.scope,'bench-note'),el('p',signature.scope,'bench-note'),cancel,el('p','Planned: '+a.pending,'bench-note'),el('p',a.limitations,'notice'));const links=el('div',undefined,'proof-links'),contract=el('a','Read exact-revision asset fixture contract'),report=el('a','Read exact-revision local profile context');contract.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/asset-streaming.md';report.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';links.append(contract,report);panel.append(links);return panel;
}
function replayPanel(data){
  const r=data.replayEvidence,hex=/^[a-f0-9]{40}$/;
  if(!r||r.sourceCommit!==data.coreCommit||!hex.test(r.sourceBlob||'')||!hex.test(r.docsBlob||'')||![r.ticks,r.players,r.entities,r.tests,r.omittedSnapshots,r.withheldAcks,r.resyncs,r.resyncTick,r.finalViewTick].every(v=>Number.isInteger(v)&&v>0)||!Array.isArray(r.layouts)||r.layouts.length!==2||![r.scope,r.outcome,r.limitations].every(x=>typeof x==='string'&&x.length>0))return null;
  const expected=['Distributed','Clustered'];if(!r.layouts.every(x=>expected.includes(x.layout)&&[x.observerBytes,x.recordMs,x.replayMs].every(v=>Number.isFinite(v)&&v>=0))||expected.some(layout=>r.layouts.filter(x=>x.layout===layout).length!==1))return null;
  const panel=el('article',undefined,'benchmark replay-panel');panel.append(el('span','Historical local sample · bounded synthetic trace','badge'),el('h3','Replay a generated world. Compare the trace.'),el('p',r.scope,'intro'));
  const grid=el('div',undefined,'replay-evidence-grid');for(const item of r.layouts){const card=el('article');card.append(el('h4',item.layout),el('strong',item.observerBytes.toLocaleString('en-US')+' bytes','main-number'),el('p','One observer · encoded application frames','bench-note'));for(const [label,value] of [['Whole-run record',item.recordMs.toFixed(3)+' ms'],['Whole-run replay',item.replayMs.toFixed(3)+' ms']]){const line=el('div',undefined,'bench-line');line.append(el('span',label),el('strong',value));card.append(line)}grid.append(card)}
  const delivery=el('div',undefined,'replay-delivery-grid');for(const [label,value] of [['Snapshots omitted',r.omittedSnapshots+' / '+r.ticks],['Other ACKs withheld',r.withheldAcks],['Explicit full resync','Tick '+r.resyncTick]]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));delivery.append(metric)}
  const facts=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Final accepted view','Tick '+r.finalViewTick],['Players / entities',r.players+' / '+r.entities.toLocaleString('en-US')],['Local replay tests',r.tests]]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));facts.append(metric)}
  panel.append(grid,delivery,facts,el('p',r.outcome,'bench-note'),el('p',r.limitations,'notice'));const links=el('div',undefined,'proof-links'),report=el('a','Read exact-revision replay evidence'),contract=el('a','Read bounded replay contract');report.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';contract.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/replay.md';links.append(report,contract);panel.append(links);return panel;
}
function diagnosticsPanel(data){
  const d=data.diagnosticsEvidence,hex=/^[a-f0-9]{40}$/;
  if(!d||d.sourceCommit!==data.coreCommit||!hex.test(d.docsBlob||'')||![d.windowSamples,d.schemaVersion,d.aggregationTests,d.readoutTests].every(v=>Number.isInteger(v)&&v>0)||!d.fixtureSample||![d.fixtureSample.appliedSnapshots,d.fixtureSample.blendedCorrections,d.fixtureSample.visiblePlaceholders].every(v=>Number.isInteger(v)&&v>=0)||![d.scope,d.available,d.pending,d.limitations].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark diagnostics-panel');panel.append(el('span','Current local client precursor · headless','badge'),el('h3','Read client health without inventing telemetry.'),el('p',d.scope,'intro'));
  const facts=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Bounded timing window',d.windowSamples+' samples'],['JSON report schema',d.schemaVersion],['Local tests',d.aggregationTests+' + '+d.readoutTests]]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));facts.append(metric)}
  const sample=el('div',undefined,'diagnostics-sample-grid');for(const [label,value] of [['Applied snapshots',d.fixtureSample.appliedSnapshots],['Blended corrections',d.fixtureSample.blendedCorrections],['Visible placeholders',d.fixtureSample.visiblePlaceholders]]){const card=el('div');card.append(el('strong',value),el('span',label));sample.append(card)}
  panel.append(facts,el('p',d.available,'bench-note'),sample,el('p','Planned: '+d.pending,'bench-note'),el('p',d.limitations,'notice'));const link=el('a','Read exact-revision client presentation and diagnostics contract');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/client-presentation.md';panel.append(link);return panel;
}
function entityInspectorPanel(data){
  const i=data.entityInspectorEvidence,hex=/^[a-f0-9]{40}$/;
  if(!i||i.sourceCommit!==data.coreCommit||!hex.test(i.docsBlob||'')||![i.viewCap,i.pageCap,i.tests,i.fixtureRemoteRows,i.fixtureTick].every(v=>Number.isInteger(v)&&v>0)||![i.scope,i.available,i.pending,i.limitations].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark entity-inspector-panel');panel.append(el('span','Current local client precursor · read only','badge'),el('h3','Inspect one accepted synthetic view.'),el('p',i.scope,'intro'));
  const facts=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Maximum copied rows',i.pageCap+' / page'],['Bounded accepted view',i.viewCap+' entries'],['Local inspector tests',i.tests]]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));facts.append(metric)}
  const sample=el('div',undefined,'entity-evidence-sample');sample.append(el('strong',i.fixtureRemoteRows),el('span','Synthetic remote row in documented tick '+i.fixtureTick+' fixture output'));
  panel.append(facts,sample,el('p',i.available,'bench-note'),el('p','Planned: '+i.pending,'bench-note'),el('p',i.limitations,'notice'));const link=el('a','Read exact-revision local entity inspector contract');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/client-presentation.md';panel.append(link);return panel;
}
function reconnectPanel(data){
  const r=data.reconnectEvidence,hex=/^[a-f0-9]{40}$/;
  if(!r||r.sourceCommit!==data.coreCommit||!hex.test(r.securityBlob||'')||!hex.test(r.docsBlob||'')||!Number.isInteger(r.maxGraceTicks)||r.maxGraceTicks<1||!Array.isArray(r.states)||r.states.length!==3||!r.states.every(x=>typeof x==='string'&&x.length>0)||![r.scope,r.resume,r.pending,r.limitations].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark reconnect-panel');panel.append(el('span','Current local fixture · trusted in process','badge'),el('h3','Reconnect without moving authority.'),el('p',r.scope,'intro'));
  const states=el('div',undefined,'reconnect-evidence-grid');for(const [index,state] of r.states.entries()){const card=el('article');card.append(el('span','0'+(index+1)),el('strong',state));states.append(card)}
  const facts=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Optional grace bound','≤ '+r.maxGraceTicks+' ticks'],['Resume baseline','Full snapshot'],['Authority','Server retained']]){const metric=el('div',undefined,'metric');metric.append(el('strong',value),el('span',label));facts.append(metric)}
  panel.append(states,facts,el('p',r.resume,'bench-note'),el('p','Planned: '+r.pending,'bench-note'),el('p',r.limitations,'notice'));const links=el('div',undefined,'proof-links'),security=el('a','Read exact-revision reconnect security boundary'),client=el('a','Read exact-revision presentation reset contract');security.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/SECURITY.md';client.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/client-presentation.md';links.append(security,client);panel.append(links);return panel;
}
function securityPanel(data){
  const s=data.securityEvidence,hex=/^[a-f0-9]{40}$/;
  if(!s||s.sourceCommit!==data.coreCommit||!hex.test(s.securityBlob||'')||!Array.isArray(s.rejectedClaims)||s.rejectedClaims.length!==5||!s.rejectedClaims.every(x=>typeof x==='string'&&x.length>0)||![s.boundary,s.localScope,s.pending].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark security-panel');panel.append(el('span','Documented boundary · local fixture only','badge'),el('h3','The server owns the world.'),el('p',s.boundary,'intro'));
  const grid=el('div',undefined,'security-evidence-grid');for(const claim of s.rejectedClaims){const card=el('div');card.append(el('span','Client claim'),el('strong',claim),el('small','Never authoritative'));grid.append(card)}
  panel.append(grid,el('p',s.localScope,'bench-note'),el('p','Still pending: '+s.pending,'notice'));const link=el('a','Read the exact-revision security boundary');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/SECURITY.md';panel.append(link);return panel;
}
function lifecyclePanel(data){
  const l=data.lifecycleEvidence;if(!l||l.sourceCommit!==data.coreCommit||!(/^[a-f0-9]{40}$/).test(l.docsBlob||'')||![l.local,l.replacement,l.limits].every(x=>typeof x==='string'&&x.length>0))return null;
  const panel=el('article',undefined,'benchmark lifecycle-panel');panel.append(el('span','Current local fixed-operation fixture','badge'),el('h3','Controlled resource lifecycle.'),el('p','A separate synthetic supervisor executes typed operations over private state. No third-party code is loaded.','intro'));
  const points=el('div',undefined,'lifecycle-points');for(const [title,description] of [['Bounded lifecycle',l.local],['Transactional replacement',l.replacement]]){const card=el('article');card.append(el('h4',title),el('p',description));points.append(card)}panel.append(points);
  if(typeof l.host==='string'&&l.host.length>0){
    const host=el('div',undefined,'host-evidence');host.append(el('span','Code present · original local fixtures only','badge'),el('h4','Config-selected local host'),el('p',l.host));
    const b=l.hostProfile;if(b&&/^[a-f0-9]{40}$/.test(b.sourceBlob||'')&&/^[a-f0-9]{40}$/.test(b.measuredCommit||'')&&[b.p99Dense,b.p99Distributed].every(a=>Array.isArray(a)&&a.length===2&&a.every(v=>Number.isFinite(v)&&v>=0))&&[b.operations,b.outputs].every(v=>Number.isInteger(v)&&v>=0)&&[b.scope,b.limitations].every(v=>typeof v==='string')){
      const measured=el('a',b.measuredCommit===data.coreCommit?'Documented local measurement revision '+b.measuredCommit.slice(0,7):'Historical local measurement · not rerun on current revision');measured.href='https://github.com/Xivonaut/flaremp/commit/'+b.measuredCommit;host.append(measured);
      host.append(el('p',b.scope,'bench-note'));const g=el('div',undefined,'host-profile-grid');
      for(const [label,values] of [['Clustered P99 (run 1 / 2)',b.p99Dense],['Distributed P99 (run 1 / 2)',b.p99Distributed]]){const m=el('div',undefined,'metric');m.append(el('strong',values.map(v=>v.toFixed(3)).join(' / ')+' ms'),el('span',label));g.append(m)}
      host.append(g,el('p',b.operations.toLocaleString('en-US')+' completed fixed operations and '+b.outputs.toLocaleString('en-US')+' inert outputs per layout.','bench-note'),el('p',b.limitations,'notice'));const report=el('a','Read the exact-revision resource host profile');report.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/performance.md';host.append(report);
      const repeat=b.regression;if(repeat&&/^[a-f0-9]{40}$/.test(repeat.measuredCommit||'')&&[repeat.p99Dense,repeat.p99Distributed].every(v=>Number.isFinite(v)&&v>=0)&&[repeat.scope,repeat.limitations].every(v=>typeof v==='string')){
        const section=el('div',undefined,'host-regression');section.append(el('h4','Metadata format 2 regression'),el('p',repeat.scope,'bench-note'));
        const link=el('a',repeat.measuredCommit===data.coreCommit?'Current documented local sample':'Historical repeat · not rerun on current revision');link.href='https://github.com/Xivonaut/flaremp/commit/'+repeat.measuredCommit;section.append(link);
        const metrics=el('div',undefined,'host-profile-grid');for(const [label,value] of [['Clustered tick P99',repeat.p99Dense],['Distributed tick P99',repeat.p99Distributed]]){const metric=el('div',undefined,'metric');metric.append(el('strong',value.toFixed(3)+' ms'),el('span',label));metrics.append(metric)}
        section.append(metrics,el('p',repeat.limitations,'notice'));host.append(section);
      }
    }panel.append(host)
  }
  panel.append(el('p',l.limits,'notice'));const link=el('a','Read exact-revision fixture lifecycle contract');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/resources.md';panel.append(link);return panel;
}
// Render only a complete, uniquely identified and revision-pinned observed job matrix.
function observedCiMatrix(data){
  const ci=data.coreCi,m=ci?.matrix;
  if(!m||ci.status!=='completed'||!(/^[a-f0-9]{40}$/).test(data.coreCommit||'')||m.sourceCommit!==data.coreCommit||m.runId!==ci.runId||typeof m.runId!=='string'||!/^\d+$/.test(m.runId)||!(/^[a-f0-9]{40}$/).test(m.docsBlob||'')||!Array.isArray(m.jobs)||m.jobs.length!==4||!Number.isSafeInteger(m.artifactsListed)||m.artifactsListed<0||!Number.isSafeInteger(m.expectedNativeArtifacts)||m.expectedNativeArtifacts<=0||typeof m.note!=='string'||!m.note)return null;
  const ids=new Set(),pairs=new Set();
  for(const j of m.jobs){if(!j||typeof j.id!=='string'||!/^\d+$/.test(j.id)||ids.has(j.id)||!['native','node'].includes(j.suite)||!['linux','windows'].includes(j.os)||pairs.has(j.suite+'/'+j.os)||j.status!=='completed'||!['success','failure','cancelled','skipped','timed_out','action_required','neutral','stale'].includes(j.conclusion)||!Number.isSafeInteger(j.stepsReturned)||j.stepsReturned<0||!['not_found','available','not_observed'].includes(j.logs))return null;ids.add(j.id);pairs.add(j.suite+'/'+j.os)}
  if(ci.conclusion==='success'&&!m.jobs.every(j=>j.conclusion==='success'))return null;
  return m;
}
function ciMatrixPanel(data){
  const m=observedCiMatrix(data);if(!m)return null;
  const panel=el('section',undefined,'ci-matrix');panel.setAttribute('aria-labelledby','ci-matrix-title');
  const title=el('h4','Independent verification lanes');title.id='ci-matrix-title';panel.append(title,el('p','Saved exact-commit CI observations. Each lane must be reviewed independently; the local test count cannot substitute for a remote result.'));
  const grid=el('div',undefined,'ci-matrix-grid');
  for(const [suite,label,scope] of [['native','Native Rust','Build, native fixtures, strict activation and private headless artifacts.'],['node','Node fixtures','Independent TypeScript, bundle integrity and local asset checks.']]){
    const lane=el('article',undefined,'ci-lane');lane.append(el('h5',label),el('p',scope));
    for(const os of ['linux','windows']){const j=m.jobs.find(x=>x.suite===suite&&x.os===os),card=el('a',undefined,'ci-job');card.href='https://github.com/Xivonaut/flaremp/actions/runs/'+m.runId+'/job/'+j.id;card.dataset.result=j.conclusion;const platform=os==='linux'?'Linux':'Windows',result=j.conclusion.replace(/_/g,' '),steps=j.stepsReturned?(j.stepsReturned+' step summaries returned'):'No step summaries returned',logs=j.logs==='not_found'?'Logs unavailable (404)':j.logs==='available'?'Logs available':'Logs not observed';card.setAttribute('aria-label',label+' · '+platform+' · '+result+' · '+steps+' · '+logs);const heading=el('div',undefined,'ci-job-heading');heading.append(el('span',platform),el('strong',result.toUpperCase()));card.append(heading,el('small',steps),el('small',logs));lane.append(card)}grid.append(lane);
  }
  const artifacts=el('div',undefined,'ci-artifacts');artifacts.append(el('strong',m.artifactsListed+' artifacts listed'),el('span','Expected native artifacts: '+m.expectedNativeArtifacts+' · not a public download.'));
  const link=el('a','Read exact-revision verification and merge gates');link.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/verification.md';panel.append(grid,artifacts,el('p',m.note,'notice'),link);return panel;
}
function evidenceJourney(data){
  const verified=data.milestones.filter(item=>item.status==='verified').length;
  const ci=data.coreCi||{};
  const section=el('section',undefined,'evidence-journey');
  section.setAttribute('aria-labelledby','evidence-journey-title');
  const head=el('div',undefined,'evidence-journey-head');
  const copy=el('div'),title=el('h3','From local proof to release truth.');title.id='evidence-journey-title';copy.append(el('span','EVIDENCE SIGNAL','evidence-journey-kicker'),title);
  head.append(copy,el('p','Every stage is labeled by what the exact saved snapshot actually proves. Motion is illustrative; the words and revision links carry the evidence.'));
  const rail=el('ol',undefined,'evidence-rail');
  const node=data.currentNodeTests;
  const current=Number.isInteger(node?.passed)&&Number.isInteger(node?.total);
  const historical=data.localTestsContext==='historical prior revision';
  const states=[
    ['fixture','Local fixture',current?node.passed+' / '+node.total+' Node tests passed':data.localTests+' Rust tests reported',historical?data.localTests+' Rust tests reported on a prior revision; no fresh native run. Local fixtures are not production acceptance.':'Code exists in owned synthetic fixtures. This is not production acceptance.'],
    ['ci','Exact-commit CI',ci.status==='completed'?(ci.conclusion||'completed').toUpperCase():'NOT OBSERVED',ci.status==='completed'?'Run '+ci.runId+' is recorded for '+data.coreCommit.slice(0,7)+'.':'No workflow result was observed for this exact revision.'],
    ['release','Verified gate',String(verified)+' milestones',verified?'Only roadmap entries explicitly marked verified count here.':'No milestone is promoted: downloads and live services remain unavailable.']
  ];
  for(const [state,label,value,detail] of states){const item=el('li',undefined,'evidence-stop evidence-'+state);item.dataset.state=state==='ci'?(ci.conclusion||ci.status||'unknown'):state;item.append(el('span',label),el('strong',value),el('small',detail));rail.append(item)}
  section.append(head,rail);const matrix=ciMatrixPanel(data);if(matrix)section.append(matrix);section.append(el('p','LOCAL FIXTURE ≠ VERIFIED RELEASE','evidence-equation'));
  return section;
}
function documentationPanel(data){
  if(!/^[a-f0-9]{40}$/.test(data.coreCommit||''))return null;
  const panel=el('section',undefined,'docs-panel');panel.append(el('h3','Developer reading room'),el('p','Private, revision-pinned source material. Local fixtures only; the production SDK and game integration are not available. These links require repository access.','intro'));
  const grid=el('div',undefined,'docs-grid');
  if(observedCiMatrix(data)){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/verification.md';a.append(el('strong','Verification and merge gates'),el('span','Independent native and Node CI, strict activation, artifact review and diagnosis'));grid.append(a)}
  for(const [name,description,path] of [['Engineering principles','Architecture rules and acceptance gates','AGENTS.md'],['Roadmap','Milestones, scope and remaining gates','ROADMAP.md'],['Security boundary','Local-only fixtures and trust boundaries','SECURITY.md'],['Performance report','Workload definitions and measured evidence','docs/performance.md'],['Checkpoint operations','Local file recovery and its limits','docs/checkpoints.md']]){
    const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/'+path;a.append(el('strong',name),el('span',description));grid.append(a);
  }if(data.transportEvidence?.sourceCommit===data.coreCommit&&/^[a-f0-9]{40}$/.test(data.transportEvidence.docsBlob||'')){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/transport.md';a.append(el('strong','Transport design'),el('span','Pending authenticated adapter and acceptance gates'));grid.append(a)}if(data.resourceEvidence?.sourceCommit===data.coreCommit&&/^[a-f0-9]{40}$/.test(data.resourceEvidence.docsBlob||'')){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/resources.md';a.append(el('strong','Resource preflight'),el('span','Local metadata, dependency planning and remaining runtime gates'));grid.append(a)}if(data.assetEvidence?.sourceCommit===data.coreCommit&&/^[a-f0-9]{40}$/.test(data.assetEvidence.docsBlob||'')){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/asset-streaming.md';a.append(el('strong','Asset fixture'),el('span','Bounded local chunks, verified cache and remaining native gates'));grid.append(a)}if(data.replayEvidence?.sourceCommit===data.coreCommit&&/^[a-f0-9]{40}$/.test(data.replayEvidence.docsBlob||'')){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/replay.md';a.append(el('strong','Replay precursor'),el('span','Bounded local trace, comparison and remaining debugger gates'));grid.append(a)}if((data.diagnosticsEvidence?.sourceCommit===data.coreCommit||data.entityInspectorEvidence?.sourceCommit===data.coreCommit||data.reconnectEvidence?.sourceCommit===data.coreCommit)&&/^[a-f0-9]{40}$/.test(data.diagnosticsEvidence?.docsBlob||data.entityInspectorEvidence?.docsBlob||data.reconnectEvidence?.docsBlob||'')){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/docs/client-presentation.md';a.append(el('strong','Client presentation'),el('span','Diagnostics, accepted-view inspection, local reconnect reset and remaining graphical gates'));grid.append(a)}if(data.securityEvidence?.sourceCommit===data.coreCommit&&/^[a-f0-9]{40}$/.test(data.securityEvidence.securityBlob||'')){const a=el('a',undefined,'docs-link');a.href='https://github.com/Xivonaut/flaremp/blob/'+data.coreCommit+'/SECURITY.md';a.append(el('strong','Authority boundary'),el('span','Untrusted clients, server ownership and production security gates'));grid.append(a)}panel.append(grid);return panel;
}
function roadmapPanel(data){
  const filters=el('div',undefined,'road-filter');filters.setAttribute('role','group');filters.setAttribute('aria-label','Filter roadmap by status');
  const label=el('p',undefined,'filter-label');label.setAttribute('aria-live','polite');const rows=el('div',undefined,'roadmap');
  const choices=[['all','All'],['code','Code present'],['verified','Verified'],['planned','Planned'],['conditional','Conditional']];
  const buttons=choices.map(([value,title])=>{const b=el('button',title,'control');b.type='button';b.dataset.filter=value;filters.append(b);return b});
  function show(filter){for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.filter===filter));const visible=data.milestones.filter(x=>filter==='all'||x.status===filter);label.textContent='Showing '+visible.length+' of '+data.milestones.length+' milestones';rows.replaceChildren();
    for(const item of visible){const row=el('article',undefined,'road-row');const title=el('div');title.append(el('strong',item.title),el('small',item.detail));row.append(el('span',item.id,'stamp'),title,el('span',item.status==='code'?'Code present':item.status==='verified'?'Verified':item.status==='conditional'?'Conditional':'Planned','badge '+(item.status==='code'||item.status==='verified'?'':'planned')));rows.append(row)}if(!visible.length)rows.append(el('p','No milestones have this status in the recorded snapshot.','notice'))}
  for(const b of buttons)b.addEventListener('click',()=>show(b.dataset.filter));show('all');return [filters,label,rows];
}
fetch('./status.json',{cache:'no-store'}).then(r=>{if(!r.ok)throw Error('snapshot');return r.json()}).then(data=>{status.replaceChildren();status.append(el('p','Snapshot: '+data.updated+' · '+data.source,'stamp'));const evidence=el('div',undefined,'evidence');const base='https://github.com/Xivonaut/flaremp/';if(/^[a-f0-9]{40}$/.test(data.coreCommit||'')){const link=el('a','Core revision '+data.coreCommit.slice(0,7));link.href=base+'commit/'+data.coreCommit;evidence.append(link);const road=el('a','Roadmap at revision');road.href=base+'blob/'+data.coreCommit+'/ROADMAP.md';evidence.append(road)}if(data.coreCi&&/^\d+$/.test(data.coreCi.runId||'')){const ci=el('a','CI: '+(data.coreCi.conclusion||data.coreCi.status),data.coreCi.conclusion==='failure'?'ci-fail':'stamp');ci.href=base+'actions/runs/'+data.coreCi.runId;evidence.append(ci)}else if(data.coreCi?.status==='not_observed')evidence.append(el('span','CI: no exact-commit run observed','stamp'));status.append(evidence,evidenceJourney(data));const g=el('div',undefined,'status-grid');const rustLabel=data.localTestsContext==='historical prior revision'?'Historical Rust tests reported':'Local Rust tests reported';const metrics=[['Milestones with code',data.milestones.filter(x=>x.status==='code').length],['Verified milestones',data.milestones.filter(x=>x.status==='verified').length],[rustLabel,data.localTests]];if(data.currentNodeTests&&Number.isInteger(data.currentNodeTests.passed)&&Number.isInteger(data.currentNodeTests.total))metrics.push(['Current Node tests passed',data.currentNodeTests.passed+' / '+data.currentNodeTests.total]);for(const [label,value] of metrics){const m=el('div',undefined,'metric');m.append(el('strong',value),el('span',label));g.append(m)}status.append(g,el('p',data.verification,'notice'));const panels=[['section-resources','Resource planning',resourcePanel(data)],['section-assets','Asset fixture',assetPanel(data)],['section-inspector','Resource inspector',resourceInspectorPanel(data)],['section-replay','Replay precursor',replayPanel(data)],['section-diagnostics','Client diagnostics',diagnosticsPanel(data)],['section-reconnect','Local reconnect',reconnectPanel(data)],['section-entity-inspector','Entity inspector',entityInspectorPanel(data)],['section-security','Authority boundary',securityPanel(data)],['section-lifecycle','Fixture lifecycle',lifecyclePanel(data)],['section-transport','Transport',transportPanel(data)],['section-soak','Fixed-memory paced sample',soakPanel(data)],['section-paced','Paced tests',pacedPanel(data)],['section-streaming','Streaming tests',benchmarkPanel(data)],['section-checkpoints','Checkpoint tests',checkpointPanel(data)],['section-docs','Documentation',documentationPanel(data)]].filter(([, ,panel])=>panel);const jump=el('div',undefined,'status-jump');jump.setAttribute('role','navigation');jump.setAttribute('aria-label','Development dashboard sections');for(const [id,label,panel] of panels){panel.id=id;const a=el('a',label);a.href='#'+id;jump.append(a)}const roadmapLink=el('a','Roadmap');roadmapLink.href='#section-roadmap';jump.append(roadmapLink);status.append(jump,...panels.map(x=>x[2]));const roadmap=roadmapPanel(data);roadmap[0].id='section-roadmap';status.append(...roadmap)}).catch(()=>{status.replaceChildren(el('p','Development snapshot unavailable. No current status can be confirmed.','notice'))});

