import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync,mkdtempSync,unlinkSync,rmdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {makePreview} from './make-preview.mjs';
import {runInNewContext} from 'node:vm';

const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const html=read('index.html');
const snapshot=JSON.parse(read('status.json'));
const script=read('site.js');
const css=read('site.css');
const evidenceCss=read('evidence.css');
const technologyCss=read('technology.css');

test('status snapshot has unique, explicit milestones and revision evidence',()=>{
  assert.equal(snapshot.milestones.length,15);
  assert.equal(new Set(snapshot.milestones.map(x=>x.id)).size,15);
  assert.ok(snapshot.milestones.every(x=>/^(code|verified|planned|conditional)$/.test(x.status)&&x.detail&&x.title));
  assert.match(snapshot.coreCommit,/^[a-f0-9]{40}$/);
  assert.match(snapshot.roadmapBlob,/^[a-f0-9]{40}$/);
  assert.ok(!Number.isNaN(Date.parse(snapshot.updated)));
  assert.ok(Number.isInteger(snapshot.localTests)&&snapshot.localTests>=0);
  assert.equal(snapshot.localTestsContext,'historical prior revision');
  assert.deepEqual(snapshot.currentNodeTests,{passed:143,total:145,skipped:2,scope:snapshot.currentNodeTests.scope});
  assert.match(snapshot.currentNodeTests.scope,/two native-only integration tests skipped/);
  assert.match(snapshot.verification,/Strict missing-path and old-binary rejection at 414c32b.*historical/);
  assert.match(snapshot.verification,/prior 0bc179a 18-test bundle suite.*historical/);
  if(snapshot.coreCi?.runId)assert.match(snapshot.coreCi.runId,/^\d+$/);
  else if(snapshot.coreCi)assert.equal(snapshot.coreCi.status,'not_observed');
});

test('navigation targets exist and motion fallback is present',()=>{
  const ids=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);
  assert.equal(ids.length,new Set(ids).size);
  for(const link of html.matchAll(/href="#([^"]+)"/g))assert.ok(ids.includes(link[1]),link[1]);
  assert.match(css,/prefers-reduced-motion/);
  assert.match(html,/<link rel="stylesheet" href="\.\/site\.css">/);
  assert.match(html,/<link rel="stylesheet" href="\.\/evidence\.css">/);
  assert.match(html,/<link rel="stylesheet" href="\.\/technology\.css">/);
  assert.match(html,/<script src="\.\/site\.js" defer><\/script>/);
  assert.match(html,/No affiliation with Rockstar Games/);
  assert.doesNotMatch(html,/<(?:script|img)[^>]+(?:src)="https?:\/\//i);
});

test('narrow evidence console preserves reading width and single-column voice controls without touching desktop styles',()=>{
  const compact=technologyCss.match(/@media\(max-width:480px\)\{\s*#progress\.section\{padding-inline:16px\}[\s\S]*?\.road-row \.badge\{grid-column:1;justify-self:start;max-width:100%;overflow-wrap:normal\}\s*\}/)?.[0];assert.ok(compact);
  assert.match(compact,/#status>\.benchmark,#status>\.docs-panel\{padding:12px\}/);assert.match(compact,/#status \.signed-bundle\{padding:10px\}/);
  assert.match(compact,/#status \.voice-story \.capacity-controls\{display:grid;grid-template-columns:minmax\(0,1fr\)/);assert.match(compact,/\.control\{width:100%;min-height:44px;line-height:1.4;text-align:left/);
  assert.match(compact,/#status \.road-row\{grid-template-columns:minmax\(0,1fr\)/);assert.match(compact,/#status \.road-row \.badge\{grid-column:1;justify-self:start/);
});

test('technology chapter atlas offers five native focusable links with explicit local/planned boundaries',()=>{
  const atlas=html.match(/<div class="technology-atlas"[\s\S]*?<\/div><\/div>/)?.[0];assert.ok(atlas);assert.match(atlas,/role="navigation" aria-labelledby="atlas-title"/);const cards=[...atlas.matchAll(/<a class="atlas-card(?: atlas-planned)?" href="#(tech-[^"]+)">([\s\S]*?)<\/a>/g)];assert.deepEqual(cards.map(x=>x[1]),['tech-streaming','tech-sync','tech-mesh','tech-world','tech-sdk']);assert.deepEqual(cards.map(x=>x[2].match(/class="atlas-status">([^<]+)/)?.[1]),['Local fixture','Local fixture','Planned','Local visibility · planned instances','Local data · planned runtime']);for(const [,id,body] of cards){assert.ok(html.includes('id="'+id+'" tabindex="-1"'));assert.match(body,/<svg[^>]+aria-hidden="true" focusable="false"/);}
  assert.match(technologyCss,/grid-template-columns:repeat\(5,minmax\(0,1fr\)\)/);assert.match(technologyCss,/max-width:640px[\s\S]*?repeat\(2,minmax\(0,1fr\)\)/);assert.match(technologyCss,/\.atlas-target:focus\{/);assert.match(technologyCss,/\.pause-motion \.atlas-sweep/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.atlas-sweep/);
});

test('role-oriented platform routes use exact focusable destinations and honest availability',()=>{
  const strip=html.match(/<section class="platform-strip"[^>]*>[\s\S]*?<\/section>/)?.[0];assert.ok(strip);assert.match(strip,/id="platform-overview" role="navigation"[^>]*tabindex="-1"/);const routes=[...strip.matchAll(/<a class="platform-route platform-(client|server|sdk)" href="#([^"]+)">([\s\S]*?)<\/a>/g)];assert.deepEqual(routes.map(x=>[x[1],x[2]]),[['client','platform-client'],['server','platform-server'],['sdk','platform-creator']]);assert.deepEqual(routes.map(x=>x[3].match(/class="platform-route-state">([^<]+)/)?.[1]),['Local fixture · launcher planned','Local fixture · release pending','Local data tools · runtime planned']);
  for(const [,role,id,body] of routes){assert.match(body,/<svg[^>]+aria-hidden="true" focusable="false"/);assert.match(body,/class="platform-route-cta"/);assert.match(html,new RegExp('id="'+id+'" tabindex="-1"'));const destination=html.split('id="'+id+'"')[1]?.split(id==='platform-creator'?'<article class="blueprint"':'</article>')[0];assert.ok(destination?.includes('href="#platform-overview"'));assert.doesNotMatch(body,/href="https?:|download=/);}
  assert.match(html,/id="creator-blueprint" tabindex="-1"/);assert.match(technologyCss,/\.platform-destination:focus/);assert.match(technologyCss,/\.pause-motion \.platform-strip \.platform-route/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.platform-strip \.platform-route/);assert.match(technologyCss,/max-width:350px\)\{\.platform-strip \.platform-route\{grid-template-columns:42px minmax\(0,1fr\)/);
});

test('decorative motion pauses offscreen for static and late-rendered sections with a safe observer fallback',()=>{
  const block=script.slice(script.indexOf('const motionRegions='),script.indexOf('// Natural-scroll, frame-coalesced cinematic camera.'));assert.ok(block.includes('observeMotionRegions(document,motionRegions)'));const make=()=>{const classes=new Set();return {classes,classList:{toggle(key,force){if(force)classes.add(key);else classes.delete(key)}}}};const a=make(),b=make(),late=make(),observed=[];let callback,opts,queries=[];class Observer{constructor(fn,options){callback=fn;opts=options;}observe(value){observed.push(value)}}
  const document={querySelectorAll:selector=>{queries.push(selector);return [a,b]}};runInNewContext(block+'\nobserveMotionRegions(lateRoot,evidenceMotionRegions);observeMotionRegions(lateRoot,evidenceMotionRegions);',{window:{IntersectionObserver:Observer},document,lateRoot:{querySelectorAll:()=>[late,a]}});assert.equal(opts.rootMargin,'160px 0px');assert.deepEqual(observed,[a,b,late]);assert.match(queries[0],/#hero-stage/);assert.match(queries[0],/#technology-atlas/);callback([{target:a,isIntersecting:false},{target:b,isIntersecting:true},{target:late,isIntersecting:false}]);assert.ok(a.classes.has('motion-offscreen'));assert.ok(!b.classes.has('motion-offscreen'));assert.ok(late.classes.has('motion-offscreen'));callback([{target:a,isIntersecting:true},{target:late,isIntersecting:true}]);assert.ok(!a.classes.has('motion-offscreen'));assert.ok(!late.classes.has('motion-offscreen'));assert.doesNotThrow(()=>runInNewContext(block+'\nobserveMotionRegions(lateRoot,evidenceMotionRegions);',{window:{},document:{querySelectorAll(){throw Error('unsupported observer must not query')}},lateRoot:{}}));assert.match(script,/status\.append\(jump,\.\.\.panels\.map\(x=>x\[2\]\),\.\.\.roadmap,directoryReturn\(\)\);renderBuildBrief\(data,panels\);observeMotionRegions\(status,evidenceMotionRegions\)/);assert.match(technologyCss,/\.motion-offscreen[^{}]+\{animation-play-state:paused!important\}/);
});

test('cinematic title and client/server simulations stay explicitly conceptual',()=>{
  assert.match(html,/<div class="hero-vi" aria-hidden="true">VI<\/div>/);
  assert.match(html,/<h1>FLARE<span>MP<\/span><\/h1>/);
  assert.match(html,/CLIENT PRESENTATION \/ CONCEPT/);
  assert.match(html,/AUTHORITATIVE LOOP \/ CONCEPT/);
  assert.match(html,/GTA VI integration conditional on an authorized interface/);
  assert.match(html,/no game integration yet/);
  assert.match(css,/\.scan-wave\{[^}]*animation:/);
  assert.match(css,/\.server-wire span::before\{[^}]*animation:/);
  assert.match(css,/\.pause-motion \*::after/);
});

test('local tick journey separates intent, authority, streaming and presentation',async()=>{
  const {ids,tickSteps}=simulate();await flush();
  assert.match(html,/One tick\.<br><em>Four truths\.<\/em>/);assert.match(html,/NO SOCKET · NO RENDERER · NO GAME DATA/);
  tickSteps[1].events.click();assert.equal(ids['#tick-journey'].dataset.step,'validate');assert.equal(tickSteps[1].attrs['aria-pressed'],'true');assert.match(ids['#tick-caption'].textContent,/before world mutation/);
  tickSteps[2].events.click();assert.equal(ids['#tick-journey'].dataset.step,'replicate');assert.match(ids['#tick-caption'].textContent,/dimension and spatial interest/);
  tickSteps[3].events.click();assert.equal(ids['#tick-journey'].dataset.step,'present');assert.equal(tickSteps[2].attrs['aria-pressed'],'false');assert.match(ids['#tick-caption'].textContent,/no renderer or game integration/);
  assert.match(technologyCss,/@keyframes tick-packet/);assert.match(technologyCss,/@keyframes tick-packet-vertical/);assert.match(technologyCss,/\.pause-motion \.tick-link i/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.tick-link i/);
});

function simulate({failure=false,reduced=false,data=snapshot,embedded}={}){
  class Element{
    constructor(tag){this.tag=tag;this.children=[];this.dataset={};this.attrs={};this.events={};this.style={};}
    append(...children){this.children.push(...children)}
    replaceChildren(...children){this.children=children}
    setAttribute(k,v){this.attrs[k]=v}
    addEventListener(k,fn){this.events[k]=fn}
  }
  const ids=Object.fromEntries(['#reallife-story','#life-caption','#build-brief-readout','#release-evidence','#motion-toggle','#motion-toggle-mobile','#tick-journey','#tick-caption','#dimension-demo','#dimension-caption','#interest-demo','#interest-caption','#sync-demo','#sync-caption','#mesh-demo','#mesh-caption','#sdk-demo','#sdk-caption','#diagnostics-concept','#diagnostics-caption','#authority-stage','#authority-caption','#entity-console','#entity-caption','#reconnect-stage','#reconnect-caption','#asset-stage','#asset-caption','#job-stage','#job-caption','#job-worker-label','#job-reserved','#job-count','#job-result','#demand-stage','#demand-group','#demand-count','#demand-delivery','#demand-result','#demand-caption','#residency-stage','#residency-count','#residency-bytes','#residency-caption','#visibility-stage','#visibility-count','#visibility-revision','#visibility-caption','#replay-stage','#replay-caption','#replay-result-text','#replay-result-detail','#soak-concept','#soak-stage','#soak-caption','#soak-p99','#soak-max','#soak-overruns','#version-demo','#version-caption','#version-result','#version-gate-detail','.version-dependency','#status'].map(s=>[s,new Element('div')]));
  const buttons=['a','b','planned'].map(d=>Object.assign(new Element('button'),{dataset:{dimension:d}}));
  const lifeButtons=['work','civic','home'].map(d=>Object.assign(new Element('button'),{dataset:{life:d}}));
  const tickSteps=['intent','validate','replicate','present'].map(d=>Object.assign(new Element('button'),{dataset:{tickStep:d}}));
  const interests=['near','wide'].map(d=>Object.assign(new Element('button'),{dataset:{interest:d}}));
  const positions=['downtown','west'].map(d=>Object.assign(new Element('button'),{dataset:{position:d}}));
  const syncs=['predict','reconcile','smooth','interpolate','hold'].map(d=>Object.assign(new Element('button'),{dataset:{sync:d}}));
  const meshes=['a','prepare','blocked','b'].map(d=>Object.assign(new Element('button'),{dataset:{mesh:d}}));
  const sdks=['preflight','lifecycle','runtime'].map(d=>Object.assign(new Element('button'),{dataset:{sdk:d}}));
  const diagnostics=['local','future'].map(d=>Object.assign(new Element('button'),{dataset:{diagnostics:d}}));
  const authorities=['intent','claim'].map(d=>Object.assign(new Element('button'),{dataset:{authority:d}}));
  const entityFilters=['all','players','objects'].map(d=>Object.assign(new Element('button'),{dataset:{entityFilter:d}}));
  const reconnects=['connected','suspended','resumed'].map(d=>Object.assign(new Element('button'),{dataset:{reconnect:d}}));
  const assetStages=['transfer','verify','cache','audit','signature','cancel-before','cancel-after'].map(d=>Object.assign(new Element('button'),{dataset:{assetStage:d}}));
  const jobStates=['batch','queued','active','closed'].map(d=>Object.assign(new Element('button'),{dataset:{jobState:d}}));
  const demandStates=['shared','one','last','settled'].map(d=>Object.assign(new Element('button'),{dataset:{demandState:d}}));
  const residencyStates=['initial','reuse','partial','released'].map(d=>Object.assign(new Element('button'),{dataset:{residencyState:d}}));
  const visibilityStates=['one','two','three','four','empty'].map(d=>Object.assign(new Element('button'),{dataset:{visibilityState:d}}));
  const replayModes=['immediate','outage'].map(d=>Object.assign(new Element('button'),{dataset:{replayMode:d}}));
  const soakLayouts=['distributed','clustered'].map(d=>Object.assign(new Element('button'),{dataset:{soakLayout:d}}));
  const versions=['match','conflict','future'].map(d=>Object.assign(new Element('button'),{dataset:{version:d}}));
  const versionValues=[new Element('span'),new Element('span')];
  const classes=new Set();
  const classList={add:x=>classes.add(x),contains:x=>classes.has(x),toggle:x=>classes.has(x)?classes.delete(x):classes.add(x)};
  const media={matches:reduced,addEventListener(){}};
  const fetches=[];if(embedded!==undefined)ids['#embedded-status']={textContent:embedded};
  runInNewContext(script,{document:{documentElement:{classList},querySelector:s=>ids[s],querySelectorAll:s=>s==='button[data-life]'?lifeButtons:s==='[data-tick-step]'?tickSteps:s==='[data-interest]'?interests:s==='button[data-position]'?positions:s==='[data-sync]'?syncs:s==='[data-mesh]'?meshes:s==='[data-sdk]'?sdks:s==='[data-diagnostics]'?diagnostics:s==='[data-authority]'?authorities:s==='[data-entity-filter]'?entityFilters:s==='[data-reconnect]'?reconnects:s==='[data-asset-stage]'?assetStages:s==='[data-job-state]'?jobStates:s==='[data-demand-state]'?demandStates:s==='[data-residency-state]'?residencyStates:s==='[data-visibility-state]'?visibilityStates:s==='[data-replay-mode]'?replayModes:s==='[data-soak-layout]'?soakLayouts:s==='[data-version]'?versions:s==='.version-main'?versionValues:buttons,createElement:t=>new Element(t)},window:{matchMedia:()=>media},fetch:async(...args)=>{fetches.push(args);return {ok:!failure,json:async()=>data}}});
  return {fetches,ids,buttons,lifeButtons,tickSteps,interests,positions,syncs,meshes,sdks,diagnostics,authorities,entityFilters,reconnects,assetStages,jobStates,demandStates,residencyStates,visibilityStates,replayModes,soakLayouts,versions,versionValues,classes};
}

const flush=()=>new Promise(resolve=>setImmediate(resolve));
test('planned Reallife city scenario remains separate from gameplay, with one active route',async()=>{
  const {ids,lifeButtons}=simulate();await flush();const story=html.split('<section class="life-story"')[1]?.split('</section>')[0];assert.ok(story);assert.match(story,/M13 · planned concept only/);assert.match(story,/CONCEPT · NO LIVE WORLD/);assert.match(story,/id="life-caption" class="demo-caption" aria-live="polite"/);assert.match(story,new RegExp(snapshot.coreCommit+'/ROADMAP.md'));assert.equal(snapshot.milestones.find(x=>x.id==='M13').status,'planned');
  for(const [i,key,phrase] of [[0,'work',/Jobs, qualifications, companies and trade/],[1,'civic',/Government, elections, laws, treasury and taxation/],[2,'home',/Real estate, dynamic weather and persistent world state/]]){lifeButtons[i].events.click();assert.equal(ids['#reallife-story'].dataset.life,key);assert.equal(lifeButtons.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(lifeButtons[i].attrs['aria-pressed'],'true');assert.match(ids['#life-caption'].textContent,phrase);assert.match(ids['#life-caption'].textContent,/Planned concept:.*not implemented gameplay/);assert.match(story,new RegExp('life-route-'+key));}
  assert.match(technologyCss,/\.life-route\{visibility:hidden/);assert.match(technologyCss,/\.life-story\[data-life="home"\] \.life-route-home\{visibility:visible/);assert.match(technologyCss,/\.pause-motion \.life-route\{animation:none!important\}/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.life-route\{animation:none!important\}/);
  assert.match(script,/#creators \.life-story, #creators \.release-card/);assert.match(technologyCss,/\.life-story \.switcher\.life-controls\{display:grid;width:100%\}/);
});
test('status render, evidence links and dimension toggle work on a synthetic DOM',async()=>{
  const {ids,buttons,classes}=simulate();await flush();
  assert.equal(ids['#status'].children.find(x=>x.className==='roadmap').children.length,15);
  assert.ok(ids['#status'].children[1].children.some(x=>x.href?.endsWith(snapshot.coreCommit)));
  if(snapshot.coreCi?.runId)assert.ok(ids['#status'].children[1].children.some(x=>x.href?.endsWith(snapshot.coreCi.runId)));
  else if(snapshot.coreCi?.status==='not_observed')assert.ok(ids['#status'].children[1].children.some(x=>x.textContent==='CI: no exact-commit run observed'));
  buttons[1].events.click();
  assert.equal(ids['#dimension-demo'].dataset.active,'b');
  assert.equal(buttons[1].attrs['aria-pressed'],'true');
  assert.equal(buttons[0].attrs['aria-pressed'],'false');
  assert.match(ids['#dimension-caption'].textContent,/Dimension B highlighted/);
  ids['#motion-toggle'].events.click();
  assert.ok(classes.has('pause-motion'));
  assert.equal(ids['#motion-toggle'].attrs['aria-pressed'],'true');
  ids['#motion-toggle'].events.click();
  assert.ok(!classes.has('pause-motion'));
});

test('unavailable snapshot does not report fictional status; system motion preference respected',async()=>{
  const {ids}=simulate({failure:true,reduced:true});await flush();
  assert.match(ids['#status'].children[0].textContent,/unavailable/);
  assert.equal(ids['#motion-toggle'].disabled,true);
});

test('portable preview embeds the exact saved snapshot without runtime fetch or substitution',async()=>{
  const options={html,css:{'site.css':css,'evidence.css':evidenceCss,'technology.css':technologyCss},script,snapshot};const preview=makePreview(options);assert.match(preview,/<title>FLAREMP — Private offline preview<\/title>/);assert.match(preview,/Private offline preview · saved evidence only/);assert.equal((preview.match(/<style>/g)||[]).length,3);assert.doesNotMatch(preview,/<script[^>]+src=|<link rel="stylesheet"/);const embedded=preview.match(/<script type="application\/json" id="embedded-status">([\s\S]*?)<\/script>/)?.[1];assert.deepEqual(JSON.parse(embedded),snapshot);assert.equal((preview.match(/<script(?: |>)/g)||[]).length,2);assert.match(preview,/<meta name="robots" content="noindex,nofollow">/);
  const hostileText={...snapshot,verification:'Text <tag> & text'};const safe=makePreview({...options,snapshot:hostileText});assert.deepEqual(JSON.parse(safe.match(/<script type="application\/json" id="embedded-status">([\s\S]*?)<\/script>/)[1]),hostileText);assert.doesNotMatch(safe,/Text <tag> & text/);assert.throws(()=>makePreview({...options,snapshot:{}}),/Invalid saved snapshot/);assert.throws(()=>makePreview({...options,html:html.replace('<link rel="stylesheet" href=".\/site.css">','')}),/Unexpected preview template/);
  const local=simulate({embedded,failure:true});await flush();assert.equal(local.fetches.length,0);assert.equal(local.ids['#status'].children.find(x=>x.className==='roadmap').children.length,15);assert.equal(local.ids['#build-brief-readout'].children[1].children[0].children[1].children[0].textContent,'143 / 145 passed');const bad=simulate({embedded:'{not json'});await flush();assert.equal(bad.fetches.length,0);assert.match(bad.ids['#status'].children[0].textContent,/unavailable/);assert.equal(bad.ids['#build-brief-readout'].children.length,0);const online=simulate();await flush();assert.equal(online.fetches.length,1);assert.equal(online.fetches[0][0],'./status.json');
  const dir=mkdtempSync(join(tmpdir(),'flaremp-preview-')),output=join(dir,'preview.html');try{const cli=fileURLToPath(new URL('make-preview.mjs',import.meta.url));assert.equal(spawnSync(process.execPath,[cli,output]).status,0);assert.equal(readFileSync(output,'utf8'),preview);assert.notEqual(spawnSync(process.execPath,[cli,output]).status,0);assert.equal(readFileSync(output,'utf8'),preview);}finally{unlinkSync(output);rmdirSync(dir)}
});

test('mobile motion controls mirror desktop state and respect the system preference',async()=>{
  const {ids,classes}=simulate();await flush();const desktop=ids['#motion-toggle'],mobile=ids['#motion-toggle-mobile'];assert.equal(desktop.textContent,'Pause animation');assert.equal(mobile.textContent,'Pause animation');mobile.events.click();assert.ok(classes.has('pause-motion'));assert.ok([desktop,mobile].every(b=>b.attrs['aria-pressed']==='true'&&b.textContent==='Resume animation'));desktop.events.click();assert.ok(!classes.has('pause-motion'));assert.ok([desktop,mobile].every(b=>b.attrs['aria-pressed']==='false'&&b.textContent==='Pause animation'));
  const reduced=simulate({reduced:true});await flush();assert.ok(['#motion-toggle','#motion-toggle-mobile'].every(id=>reduced.ids[id].disabled&&reduced.ids[id].textContent==='Motion reduced by system'));reduced.ids['#motion-toggle-mobile'].events.click();assert.ok(!reduced.classes.has('pause-motion'));
  assert.match(html,/class="motion-dock" role="group" aria-label="Mobile page controls"/);assert.match(html,/id="page-top" tabindex="-1"/);assert.match(html,/href="#page-top" class="motion-top-link"/);assert.match(technologyCss,/\.motion-dock\{display:none\}/);assert.match(technologyCss,/max-width:800px\)\{\.js #motion-toggle\{display:none\}\.js \.motion-dock\{position:sticky;top:0/);assert.match(technologyCss,/scroll-padding-top:64px/);
});

test('intro build brief separates saved local checks, exact CI and verified milestones',async()=>{
  const brief=ids=>ids['#build-brief-readout'].children;
  const values=ids=>brief(ids)[1].children.map(x=>x.children[1].children[0].textContent);
  const {ids}=simulate();await flush();assert.deepEqual(values(ids),['143 / 145 passed','0 / 4 successful','0 / 15']);assert.equal(brief(ids)[0].children[1].attrs.datetime,snapshot.updated);assert.ok(brief(ids)[0].children[3].href.endsWith(snapshot.coreCommit));assert.equal(brief(ids)[1].children[1].dataset.result,'blocked');assert.match(brief(ids)[1].children[0].children[1].children[1].textContent,/2 skipped · not native acceptance/);
  const {ids:stale}=simulate({data:{...snapshot,coreCi:{...snapshot.coreCi,matrix:{...snapshot.coreCi.matrix,sourceCommit:'0'.repeat(40)}}}});await flush();assert.deepEqual(values(stale),['143 / 145 passed','Not confirmed','0 / 15']);
  const {ids:bad}=simulate({data:{...snapshot,updated:'2026-02-31T00:00:00Z'}});await flush();assert.deepEqual(values(bad),['Not confirmed','Not confirmed','Not confirmed']);
  const {ids:contradiction}=simulate({data:{...snapshot,currentNodeTests:{...snapshot.currentNodeTests,passed:snapshot.currentNodeTests.total},milestones:snapshot.milestones.map((x,i)=>i===0?{...x,status:'verified'}:x)}});await flush();assert.deepEqual(values(contradiction),['Not confirmed','0 / 4 successful','Not confirmed']);
  const {ids:failed}=simulate({failure:true});await flush();assert.equal(brief(failed).length,0);assert.match(html,/id="build-brief-readout" aria-live="polite"/);assert.match(html,/Current snapshot not confirmed/);assert.match(html,/Saved observations, not live telemetry or release approval/);assert.match(technologyCss,/\.brief-grid\{grid-template-columns:1fr\}/);
});

test('mailbox stages distinguish pending from applied and reject malformed evidence',async()=>{
  const find=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle mailbox-story');
  const {ids}=simulate();await flush();const panel=find(ids),m=snapshot.assetEvidence.latestViewMailbox;assert.ok(panel);assert.match(panel.children[0].textContent,/Historical local synthetic fixture/);assert.equal(m.measuredCommit,'eb5f80e21b1d8e57e50d743379c11e55d11f5787');assert.equal(m.offers,m.applied+m.coalesced);assert.equal(m.physicalJobs,m.coldLoads+m.warmHits);assert.equal(m.residentBytes,m.uniqueAssets*m.assetBytes);const controls=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='capacity-scene mailbox-scene'),rack=scene.children[0],caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(rack.attrs['aria-hidden'],'true');assert.equal(rack.children.length,10);
  for(const [i,key,count,last] of [[0,'burst',0,'candidate'],[1,'keep',9,'candidate'],[2,'apply',9,'verified']]){controls.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(controls.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(rack.children.filter(x=>x.dataset.result==='coalesced').length,count);assert.equal(rack.children.at(-1).dataset.result,last)}assert.match(caption.textContent,/No automatic background processing/);assert.match(m.limitations,/not simulation ticks, network latency/);
  for(const invalid of [{...m,maxPending:2},{...m,applied:31},{...m,offerMs:{...m.offerMs,p95Ms:0}},{...m,settlementMs:{...m.settlementMs,samples:300}},{...m,finalReservedBytes:1}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,latestViewMailbox:invalid}}});await flush();assert.equal(find(bad),undefined)}assert.match(evidenceCss,/\.pause-motion \.mailbox-rack i/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.mailbox-rack i/);
});
test('segmented local view concept separates incomplete, complete and terminal states',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle ingress-story');
  const {ids}=simulate();await flush();const panel=get(ids),v=snapshot.assetEvidence.segmentedViewIngress;assert.ok(panel);assert.match(panel.children[0].textContent,/Historical local synthetic fixture/);assert.equal(v.measuredCommit,'af111f51c16ab2abf3259ec8ed1c8a3cc3481d22');assert.equal(v.recordBytes,v.prefixBytes+v.payloadBytes);assert.equal(v.totalRecordBytes,v.offers*v.recordBytes);assert.equal(v.applied+v.coalesced,v.offers);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='ingress-scene'),segments=scene.children[0].children[0],meter=scene.children[1],caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(segments.attrs['aria-hidden'],'true');assert.equal(segments.children.length,3);
  for(const [i,key,count,value] of [[0,'split',1,'Incomplete'],[1,'assemble',2,'Bounded partial'],[2,'complete',3,'1 pending maximum'],[3,'stop',0,'Ingress closed']]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(segments.children.filter(x=>x.dataset.result==='arrived').length,count);assert.equal(meter.children[1].textContent,value)}assert.match(caption.textContent,/not a failure in the 300-view profile/);assert.ok(segments.children.every(x=>x.dataset.result==='discarded'));assert.match(v.limitations,/not server ticks, network latency/);
  for(const bad of [{...v,recordBytes:12840},{...v,totalRecordBytes:3852301},{...v,peakPartialPayloadBytes:12838},{...v,maxPending:2},{...v,finalPartialBytes:1},{...v,offerMs:{...v.offerMs,p99Ms:0}},{...v,settlementMs:{...v.settlementMs,samples:300}},{...v,protocolDocsBlob:'bad'}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,segmentedViewIngress:bad}}});await flush();assert.equal(get(invalid),undefined)}assert.match(evidenceCss,/\.pause-motion \.ingress-transport i::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.ingress-transport i::before/);
});
test('finite native batch concept distinguishes source, local harness and unverified native gate',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle finite-batch-story');
  const {ids}=simulate();await flush();const panel=get(ids),b=snapshot.assetEvidence.finiteNativeBatch;assert.ok(panel);assert.equal(b.sourceCommit,snapshot.coreCommit);assert.equal(b.measuredCommit,'a73318d4ab521765d06c69afe874088dd1c24825');assert.equal(b.localBatchBytes,b.localOffers*b.localRecordBytes);assert.equal(b.localOffers,b.localApplied+b.localCoalesced);assert.match(panel.children[0].textContent,/Native code present · historical local Node harness passed · native acceptance pending/);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='capacity-scene finite-batch-scene'),rack=scene.children[0],caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(rack.attrs['aria-hidden'],'true');assert.equal(rack.children.length,4);assert.equal(caption.attrs['aria-live'],'polite');
  for(const [i,key,coalesced,verified,value] of [[0,'source',0,0,'4-view cap'],[1,'local',3,1,'1 applied / 3 coalesced'],[2,'gate',0,0,'Unverified']]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(rack.children.filter(x=>x.dataset.result==='coalesced').length,coalesced);assert.equal(rack.children.filter(x=>x.dataset.result==='verified').length,verified);assert.equal(scene.children[1].children[1].textContent,value);if(key==='local')assert.match(caption.textContent,/not native output/)}assert.match(caption.textContent,/Current exact-commit CI is not green/);assert.match(b.limitations,/not measured process memory/);
  for(const invalid of [{...b,nativeBuild:'passed'},{...b,nativeIntegration:'passed'},{...b,nativeCaptureCap:5},{...b,localBatchBytes:51364},{...b,localCoalesced:4},{...b,localFinalReservedBytes:1},{...b,verificationDocsBlob:'0'.repeat(40)},{...b,repeat:{...b.repeat,offerMs:{...b.repeat.offerMs,p99Ms:0}}}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,finiteNativeBatch:invalid}}});await flush();assert.equal(get(bad),undefined)}assert.match(evidenceCss,/\.pause-motion \.batch-rack i/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.batch-rack i/);
});
test('async local reader separates reading, EOF, explicit apply and alternate cancellation',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle async-reader-story');
  const {ids}=simulate();await flush();const panel=get(ids),r=snapshot.assetEvidence.asyncLocalReader;assert.ok(panel);assert.equal(r.measuredCommit,'bd934d43d93589a6599144917f4116552a520d79');assert.equal(r.offers,r.coalesced+r.pendingAtEof);assert.equal(r.ready+r.omitted+1,r.viewRecords);assert.equal(r.samples,1);assert.match(panel.children[0].textContent,/Historical local Node fixture/);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='reader-scene'),caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(scene.children.length,3);
  for(const [i,key,values,active] of [[0,'read',['900 chunks','≤ 1 pending','0 jobs'],[0,1]],[1,'eof',['300 offers','1 pending','0 jobs'],[1]],[2,'apply',['Closed','1 applied','4 loads'],[2]],[3,'cancel',['Closed','Prior state','Not applied'],[0,1]]]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.deepEqual(scene.children.map(x=>x.children[1].textContent),values);assert.deepEqual(scene.children.map((x,j)=>x.dataset.active),[0,1,2].map(j=>String(active.includes(j))));if(key==='cancel')assert.match(caption.textContent,/Not a failure in the successful 300-view profile/)}assert.match(r.limitations,/No percentile/);assert.match(r.limitations,/No continuous native pipe supervision/);
  for(const bad of [{...r,coalesced:300},{...r,pendingAtEof:2},{...r,physicalJobsBeforeApply:1},{...r,ready:65},{...r,peakChunkBytes:12837},{...r,finalReservedBytes:1},{...r,samples:2},{...r,readMs:-1},{...r,protocolDocsBlob:'0'.repeat(40)}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,asyncLocalReader:bad}}});await flush();assert.equal(get(invalid),undefined)}assert.match(evidenceCss,/\.pause-motion \.reader-stage::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.reader-stage::before/);
});
test('finite supervised fixture separates output, successful close, apply and rejection',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle pipe-story');
  const {ids}=simulate();await flush();const panel=get(ids),p=snapshot.assetEvidence.supervisedFixturePipe;assert.ok(panel);assert.equal(p.measuredCommit,'03f45691aaa3e47553dddbc87a8a481c493e7d10');assert.equal(p.currentVerificationDocsBlob,snapshot.coreCi.matrix.docsBlob);assert.notEqual(p.verificationDocsBlob,p.currentVerificationDocsBlob);assert.equal(p.offers,p.applied+p.coalesced);assert.equal(p.nativeExecution,'unverified');assert.match(panel.children[0].textContent,/Historical local Node child fixture · native code present · native acceptance pending/);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='pipe-scene'),rack=scene.children[0],caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(rack.attrs['aria-hidden'],'true');assert.equal(rack.children.length,4);assert.equal(caption.attrs['aria-live'],'polite');
  for(const [i,key,gate,work,verified] of [[0,'output','Pending','0 jobs',0],[1,'accepted','Accepted locally','0 jobs',0],[2,'applied','Accepted locally','1 verified job',1],[3,'rejected','Rejected','0 jobs',0]]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(scene.children[1].children[1].textContent,gate);assert.equal(scene.children[2].children[1].textContent,work);assert.equal(rack.children.filter(x=>x.dataset.result==='verified').length,verified);if(key==='applied')assert.match(caption.textContent,/not native verification/)}assert.match(caption.textContent,/not a failure of the successful fixture/);assert.match(p.limitations,/not a general launcher/);
  for(const bad of [{...p,nativeExecution:'passed'},{...p,source:'native'},{...p,outputBytes:365},{...p,coalesced:4},{...p,rejectedAdmission:1},{...p,finalReservedBytes:1},{...p,verificationDocsBlob:'0'.repeat(40)},{...p,repeat:{...p.repeat,samples:2}},{...p,repeat:{...p.repeat,readMs:-1}}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,supervisedFixturePipe:bad}}});await flush();assert.equal(get(invalid),undefined)}assert.match(evidenceCss,/\.pause-motion \.pipe-stack i/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.pipe-stack i/);
});
test('local presentation connection lifecycle separates drained owner, cache and fresh owner',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle connection-story');
  const {ids}=simulate();await flush();const panel=get(ids),c=snapshot.assetEvidence.presentationConnectionLifecycle;assert.ok(panel);assert.equal(c.measuredCommit,'3028f54f9ba046ed23c83f5ee82608abc8e5b0d1');assert.equal(c.physicalJobs,c.coldLoads+c.warmHits);assert.equal(c.readyPerCycle+c.omittedPerCycle+1,c.viewRecords);assert.equal(c.retainedOwnerAfterDisconnect,false);assert.match(panel.children[0].textContent,/Historical local Node fixture/);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='connection-scene'),caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(scene.children.length,3);assert.equal(scene.children[1].children.at(-1).attrs['aria-hidden'],'true');assert.equal(scene.children[1].children.at(-1).children.length,4);assert.equal(scene.dataset.state,'stale');assert.equal(group.children.length,5);assert.equal(group.children[4].attrs['aria-pressed'],'true');
  for(const [i,key,values] of [[0,'cold',['64 ready','4 local loads','Not connected']],[1,'drain',['Drained','Contents retained','Not connected']],[2,'fresh',['Released','4 verified hits','64 ready']],[3,'failed',['Fenced','Separate cache','Not connected']],[4,'stale',['Rejected / no-op','Separate content','Unaffected']]]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.deepEqual(scene.children.map(x=>x.children[1].textContent),values);if(key==='fresh')assert.match(caption.textContent,/Not automatic or network reconnect/);if(key==='failed')assert.match(caption.textContent,/not a failed cycle in the successful three-cycle profile/)}assert.match(caption.textContent,/late old disconnect is a no-op/);assert.match(caption.textContent,/not authentication/);assert.match(c.limitations,/already-settled disconnect observations/);
  for(const bad of [{...c,scopedHandleRegression:false},{...c,tests:4},{...c,retainedOwnerAfterDisconnect:true},{...c,warmHits:9},{...c,readyPerCycle:65},{...c,finalReservedBytes:1},{...c,resetTick:1},{...c,observations:c.observations.slice(1)},{...c,observations:c.observations.map((o,i)=>i===1?{...o,disconnectMs:-1}:o)},{...c,clientDocsBlob:'0'.repeat(40)}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,presentationConnectionLifecycle:bad}}});await flush();assert.equal(get(invalid),undefined)}assert.match(evidenceCss,/\.pause-motion \.connection-content i/);assert.match(evidenceCss,/\.pause-motion \.connection-scene\[data-state="stale"\]/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.connection-content i/);
});
test('local lifecycle report keeps bounded timing windows distinct from the three-cycle profile',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle lifecycle-report-story');const {ids}=simulate();await flush();const p=get(ids),c=snapshot.assetEvidence.presentationLifecycleReport;assert.ok(p);assert.equal(c.sourceCommit,snapshot.coreCommit);assert.notEqual(c.measuredCommit,snapshot.coreCommit);assert.match(p.children[0].textContent,/Historical 71e18da/);const g=p.children.find(x=>x.className==='capacity-controls'),s=p.children.find(x=>x.className==='lifecycle-report-scene'),caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(s.dataset.state,'profile');assert.equal(s.children[0].children[0].textContent,'3 cycles');for(const window of s.children.slice(1)){assert.equal(window.children[1].textContent,'3 / 128 samples');assert.equal(window.children[2].children.length,16);assert.equal(window.children[2].children[0].dataset.fill,'partial');assert.equal(window.children[2].attrs['aria-hidden'],'true');}g.children[1].events.click();assert.equal(s.dataset.state,'rollover');assert.equal(g.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);for(const window of s.children.slice(1)){assert.equal(window.children[1].textContent,'128 / 128 samples');assert.ok(window.children[2].children.every(x=>x.dataset.fill==='full'));}assert.match(caption.textContent,/Separate 130-cycle local regression/);g.children[0].events.click();assert.equal(s.dataset.state,'profile');assert.match(caption.textContent,/only three observations/);assert.match(c.limitations,/not representative latency percentiles/);
  for(const bad of [{...c,remainingOwners:1},{...c,recordBytes:38522},{...c,warmHits:9},{...c,retainedSamples:130},{...c,readMs:{...c.readMs,samples:130}},{...c,drainMs:{...c.drainMs,p99:-1}},{...c,architectureDocsBlob:'0'.repeat(40)},{...c,measuredCommit:'0'.repeat(40)}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,presentationLifecycleReport:bad}}});await flush();assert.equal(get(invalid),undefined)}assert.match(evidenceCss,/\.pause-motion \.lifecycle-report-rack i/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.lifecycle-report-rack i/);
});
test('fixed presentation policy shows three documented cycles with identical bounds',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle fixed-policy-story');const {ids}=simulate();await flush();const p=get(ids),c=snapshot.assetEvidence.fixedPresentationPolicy;assert.ok(p);assert.equal(c.sourceCommit,snapshot.coreCommit);assert.equal(c.measuredCommit,'0ff42ce31295de988bd2b58b785d744d42746082');assert.match(p.children[0].textContent,/Historical 0ff42ce/);const bounds=p.children.find(x=>x.className==='fixed-policy-bounds'),group=p.children.find(x=>x.className==='capacity-controls'),scene=p.children.find(x=>x.className==='fixed-policy-scene'),caption=p.children.find(x=>x.className==='capacity-caption');assert.deepEqual(bounds.children.map(x=>x.children[1].textContent),['64 members','16','2 MiB','2 MiB']);assert.equal(group.attrs['role'],'group');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(scene.children[1].children[1].children.length,4);
  for(const [i,o] of c.observations.entries()){group.children[i].events.click();assert.equal(scene.dataset.cycle,String(o.cycle));assert.equal(scene.dataset.mode,i===0?'cold':'warm');assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(group.children[i].attrs['aria-pressed'],'true');assert.equal(scene.children[2].children[1].textContent,String(o.frames));assert.equal(scene.children[2].children[2].textContent,o.encodedBytes.toLocaleString('en-US')+' local encoded bytes');assert.match(scene.children[2].children[3].textContent,/one local observation/);assert.match(caption.textContent,/zero final reservations/);assert.match(caption.textContent,/not wire bytes/);}assert.equal(c.warmHits,8);assert.equal(c.finalReservedBytes,0);assert.ok(p.children.some(x=>x.textContent?.includes('refuses overflow instead of truncating')));
  for(const bad of [{...c,sourceCommit:'0'.repeat(40)},{...c,measuredCommit:'0'.repeat(40)},{...c,clientDocsBlob:'invalid'},{...c,selected:65},{...c,knownCacheBytes:0},{...c,finalReservedBytes:1},{...c,warmHits:9},{...c,observations:c.observations.slice(0,2)},{...c,observations:c.observations.map((x,i)=>i===1?{...x,frames:1}:x)}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,fixedPresentationPolicy:bad}}});await flush();assert.equal(get(invalid),undefined);}
  assert.match(evidenceCss,/\.pause-motion \.fixed-policy-rack b/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.fixed-policy-rack b/);
});
test('voice recipient concept separates three local modes, permission denial and aggregate samples',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark voice-panel');const {ids}=simulate();await flush();const p=get(ids),v=snapshot.voiceEvidence;assert.ok(p);assert.equal(v.measuredCommit,"cc71f9402fc6c8523cad06a375f25da0b6572ea1");assert.equal(v.revalidation.measuredCommit,"afedf9cc024d056e42f12a0a4467cc6d0e33afbb");assert.equal(v.workBudget.sourceCommit,'81d15f160c9630886bc5fd982a306501286f72e3');assert.equal(v.fanoutBudget.sourceCommit,'882a254fd3830bfb94a34e12b8213fa53c5f85c3');assert.equal(v.blockPolicy.sourceCommit,snapshot.coreCommit);assert.equal(v.callsPerLayout,38400);assert.deepEqual(v.layouts.map(l=>[l.proximity,l.radio,l.phone]),[[0,89600,12800],[409600,89600,12800]]);
  const story=p.children.find(x=>x.className==='signed-bundle voice-story'),group=story.children.find(x=>x.className==='capacity-controls'),scene=story.children.find(x=>x.className==='voice-scene'),nodes=scene.children[1].children,caption=story.children.find(x=>x.className==='capacity-caption');assert.equal(group.attrs.role,'group');assert.equal(caption.attrs['aria-live'],'polite');
  for(const [i,mode,phrase] of [[0,'proximity',/Same dimension and within the inclusive radius/],[1,'radio',/Matching trusted channel membership/],[2,'phone',/reciprocal current peer identity and generation/],[0,'proximity',/Same dimension/]]){group.children[i].events.click();assert.equal(scene.dataset.mode,mode);assert.equal(group.children.filter(b=>b.attrs['aria-pressed']==='true').length,1);assert.equal(group.children[i].attrs['aria-pressed'],'true');assert.deepEqual(nodes.map((n,j)=>n.dataset.result),nodes.map((n,j)=>i===j?'eligible':'excluded'));assert.equal(nodes[3].children.at(-1).textContent,'Listen denied');assert.match(caption.textContent,phrase);assert.match(caption.textContent,/No audio is emitted/);}
  const profiles=story.children.find(x=>x.className==='voice-profiles');assert.equal(profiles.children.length,2);assert.match(profiles.children[1].children.at(-1).textContent,/per 384 route calls: 2.591 \/ 3.475 \/ 6.632 ms/);assert.match(v.limitations,/No microphone, voice codec, audio/);assert.ok(story.children.find(x=>x.className==='proof-links').children.every(a=>a.href.includes(v.measuredCommit)));
  for(const bad of [{...v,sourceCommit:'0'.repeat(40)},{...v,measuredCommit:'0'.repeat(40)},{...v,docsBlob:'invalid'},{...v,maxRecipients:33},{...v,participants:129},{...v,callsPerLayout:1},{...v,layouts:v.layouts.slice(1)},{...v,layouts:v.layouts.map((x,i)=>i===1?{...x,proximity:409601}:x)},{...v,layouts:v.layouts.map((x,i)=>i===1?{...x,p99Ms:0}:x)}]){const {ids:badIds}=simulate({data:{...snapshot,voiceEvidence:bad}});await flush();assert.equal(get(badIds),undefined);}
  assert.match(evidenceCss,/\.pause-motion \.voice-node i/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.voice-node i/);
});
test('latest increment shortcut links only to current rendered evidence and offers native return',async()=>{
  const getBrief=ids=>ids['#build-brief-readout'].children.find(x=>x.className==='brief-latest');const getConcept=ids=>ids['#status'].children.find(x=>x.className==='benchmark voice-panel')?.children.find(x=>x.className==='signed-bundle voice-story');
  const {ids}=simulate();await flush();const brief=getBrief(ids),concept=getConcept(ids);assert.ok(brief&&concept);assert.equal(snapshot.latestIncrement.sourceCommit,snapshot.coreCommit);assert.equal(concept.id,'voice-routing-concept');assert.equal(concept.attrs.tabindex,'-1');assert.equal(brief.children[0].attrs['aria-hidden'],'true');assert.equal(brief.children[0].children.length,3);assert.equal(brief.children[0].children[2].dataset.result,'pending');assert.match(brief.children[1].children[2].textContent,/actual audio, transport and production voice remain unverified/);assert.equal(brief.children[1].children[3].children[0].href,'#'+concept.id);assert.ok(brief.children[1].children[3].children[1].href.endsWith(snapshot.coreCommit+'/ROADMAP.md'));assert.equal(concept.children.at(-1).href,'#build-brief-title');assert.match(html,/id="build-brief-title" tabindex="-1"/);
  for(const data of [{...snapshot,latestIncrement:{...snapshot.latestIncrement,sourceCommit:'0'.repeat(40)}},{...snapshot,latestIncrement:{...snapshot.latestIncrement,key:'unknown'}},{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,measuredCommit:'0'.repeat(40)}},{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,maxRecipients:33}},{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,docsBlob:'invalid'}},{...snapshot,updated:'invalid'},{...snapshot,milestones:snapshot.milestones.map(x=>x.id==='M07'?{...x,status:'planned'}:x)}]){const {ids:bad}=simulate({data});await flush();assert.equal(getBrief(bad),undefined);assert.ok(!getConcept(bad)?.children.some(x=>x.className==='brief-return'));}
  assert.match(technologyCss,/\.brief-latest\{grid-template-columns:1fr\}/);assert.match(evidenceCss,/\.voice-story:focus/);
});

test('one-use voice plan illustrates only original eligible recipients and rejects stale evidence',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark voice-panel')?.children.find(x=>x.className==='signed-bundle voice-story')?.children.find(x=>x.className==='voice-plan');const {ids}=simulate();await flush();const p=get(ids),r=snapshot.voiceEvidence.revalidation;assert.ok(p);const g=p.children.find(x=>x.className==='capacity-controls'),grid=p.children.find(x=>x.className==='voice-plan-grid'),caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');
  for(const [i,stage,results] of [[0,'captured',['Captured','Captured','Not captured']],[1,'rechecked',['Retained','Revoked','Not added']],[2,'consumed',['No result','No result','No result']]]){g.children[i].events.click();assert.equal(grid.dataset.stage,stage);assert.deepEqual(grid.children.map(x=>x.children.at(-1).textContent),results);assert.equal(g.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(grid.children.filter(x=>x.dataset.result==='eligible').length,2-i);}assert.match(caption.textContent,/repeated consume returns no results/);
  assert.equal(r.plansPerLayout,12800);assert.equal(r.retainedResults,44800);assert.equal(r.originalResults,89600);assert.match(p.children.find(x=>x.className==='voice-profiles').children[0].children[2].textContent,/0.449 \/ 0.964 \/ 1.297 ms/);
  for(const bad of [{...r,measuredCommit:'0'.repeat(40)},{...r,retainedResults:89601},{...r,maxRevisionAdvance:2},{...r,plansPerLayout:1}]){const {ids:invalid}=simulate({data:{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,revalidation:bad}}});await flush();assert.equal(get(invalid),undefined);assert.ok(!invalid['#build-brief-readout'].children.some(x=>x.className==='brief-latest'));}assert.match(evidenceCss,/\.pause-motion \.voice-plan-cell i\{animation:none!important\}/);
});
test('voice work-budget illustration distinguishes full, rejected and accepted snapshots',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark voice-panel')?.children.find(x=>x.className==='signed-bundle voice-story')?.children.find(x=>x.className==='voice-budget');const {ids}=simulate();await flush();const p=get(ids),w=snapshot.voiceEvidence.workBudget;assert.ok(p);const controls=p.children.find(x=>x.className==='capacity-controls'),grid=p.children.find(x=>x.className==='voice-budget-grid'),caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');
  for(const [i,key,counts,phrase] of [[0,'full',['8 / 8 admitted','1,024 / 1,024 admitted'],/caps are reached/],[1,'rejected',['8 / 8 admitted','1,024 / 1,024 admitted'],/No budget reset/],[2,'accepted',['0 / 8 admitted','0 / 1,024 admitted'],/resets both local work counts/]]){controls.children[i].events.click();assert.equal(grid.dataset.stage,key);assert.deepEqual(grid.children.map(x=>x.children[1].textContent),counts);assert.equal(controls.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(grid.children.every(x=>x.dataset.result===(i===2?'empty':'full')),true);assert.match(caption.textContent,phrase);}
  assert.deepEqual(w.layouts.map(x=>[x.admitted,x.denied,x.trackedSenders]),[[1024,128,128],[1024,128,128]]);assert.ok(p.children.find(x=>x.className==='proof-links').children.every(x=>x.href.includes(w.sourceCommit)));assert.match(w.scope,/Historical 81d15f1/);assert.match(w.limitations,/Not time-based rate limiting/);
  for(const bad of [{...w,sourceCommit:'0'.repeat(40)},{...w,maxPerSender:9},{...w,maxPerRevision:1025},{...w,layouts:w.layouts.map(x=>({...x,denied:129}))}]){const {ids:invalid}=simulate({data:{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,workBudget:bad}}});await flush();assert.equal(get(invalid),undefined);assert.ok(!invalid['#build-brief-readout'].children.some(x=>x.className==='brief-latest'));}assert.match(evidenceCss,/\.pause-motion \.voice-budget-meter i\{animation:none!important;transition:none!important\}/);
});

test('voice fanout concept separates logical bytes, whole refusal and reset with exact revision evidence',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark voice-panel')?.children.find(x=>x.className==='signed-bundle voice-story')?.children.find(x=>x.className==='voice-fanout');const {ids,fetches}=simulate();await flush();const p=get(ids),f=snapshot.voiceEvidence.fanoutBudget;assert.ok(p);const controls=p.children.find(x=>x.className==='capacity-controls'),scene=p.children.find(x=>x.className==='fanout-scene'),caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.equal(scene.children[2].attrs['aria-hidden'],'true');
  for(const [i,key,value,phrase] of [[0,'recorded','260,400 / 262,144 logical bytes',/93 of 128 plans admitted, 35 denied/],[1,'refused','260,400 / 262,144 logical bytes',/no partial charge/],[2,'reset','0 / 262,144 logical bytes',/rejected snapshot does not/]]){controls.children[i].events.click();assert.equal(scene.dataset.stage,key);assert.equal(scene.children[1].textContent,value);assert.equal(controls.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.match(caption.textContent,phrase)}
  assert.deepEqual(f.layouts.map(x=>[x.admitted,x.denied,x.accountedBytes]),[[93,35,260400],[93,35,260400]]);assert.match(f.limitations,/not actual wire bandwidth/);assert.ok(p.children.find(x=>x.className==='proof-links').children.every(x=>x.href.includes(f.sourceCommit)));assert.equal(fetches.length,1);
  for(const bad of [{...f,sourceCommit:'0'.repeat(40)},{...f,maxRevisionBytes:262145},{...f,sampleRecipients:8},{...f,layouts:f.layouts.map(x=>({...x,accountedBytes:260401}))}]){const {ids:invalid}=simulate({data:{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,fanoutBudget:bad}}});await flush();assert.equal(get(invalid),undefined);assert.ok(!invalid['#build-brief-readout'].children.some(x=>x.className==='brief-latest'))}assert.match(evidenceCss,/\.pause-motion \.fanout-meter i/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.fanout-meter i/);
});

test('local recipient block concept distinguishes directions and pending plans without offering real moderation',async()=>{
  const get=ids=>ids['#status'].children.find(x=>x.className==='benchmark voice-panel')?.children.find(x=>x.className==='signed-bundle voice-story')?.children.find(x=>x.className==='voice-block');const {ids,fetches}=simulate();await flush();const p=get(ids),b=snapshot.voiceEvidence.blockPolicy;assert.ok(p);const controls=p.children.find(x=>x.className==='capacity-controls'),grid=p.children.find(x=>x.className==='voice-block-grid'),caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');
  for(const [i,key,labels,phrase] of [[0,'eligible',['Eligible in example','Eligible in example'],/No audio is delivered/],[1,'blocked',['Excluded by block','Independent selection'],/opposite direction is evaluated independently/],[2,'pending',['Not added','Not evaluated'],/never adds a newly unblocked recipient/]]){controls.children[i].events.click();assert.equal(grid.dataset.stage,key);assert.deepEqual(grid.children.map(x=>x.children[2].textContent),labels);assert.equal(controls.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.match(caption.textContent,phrase)}
  assert.deepEqual(b.layouts.map(x=>[x.radioPairs,x.phonePairs]),[[768,0],[768,0]]);assert.equal(b.maxBlockedSenders,16);assert.match(b.limitations,/not persistent account blocking/);assert.ok(p.children.find(x=>x.className==='proof-links').children.every(x=>x.href.includes(snapshot.coreCommit)));assert.equal(fetches.length,1);
  for(const bad of [{...b,sourceCommit:'0'.repeat(40)},{...b,maxBlockedSenders:17},{...b,participants:129},{...b,layouts:b.layouts.map(x=>({...x,phonePairs:1}))}]){const {ids:invalid}=simulate({data:{...snapshot,voiceEvidence:{...snapshot.voiceEvidence,blockPolicy:bad}}});await flush();assert.equal(get(invalid),undefined);assert.ok(!invalid['#build-brief-readout'].children.some(x=>x.className==='brief-latest'))}assert.match(evidenceCss,/\.pause-motion \.voice-block-route i::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.voice-block-route i::after/);
});

test('SDK cinematic active scene and authority footer use independent responsive grid rows',()=>{
  assert.match(technologyCss,/\.studio \.sdk-cinematic\{display:grid;grid-template-rows:1fr auto/);assert.match(technologyCss,/\.sdk-cinematic \.sdk-scene\{position:relative;inset:auto;grid-row:1;grid-column:1;display:none!important/);assert.match(technologyCss,/\.sdk-cinematic \.sdk-authority\{position:relative;inset:auto;grid-row:2/);assert.match(technologyCss,/\.sdk-cinematic\[data-phase="runtime"\] \.sdk-runtime\{display:grid!important/);assert.match(technologyCss,/\.pause-motion \.sdk-cinematic \.sdk-scene\{animation:none!important\}/);assert.match(technologyCss,/\.sdk-cinematic \.sdk-lifecycle\{grid-template-columns:minmax\(0,1fr\)/);
});

test('interactive interest illustration and local-only performance panel',async()=>{
  const {ids,interests}=simulate();await flush();
  interests[1].events.click();
  assert.equal(ids['#interest-demo'].dataset.range,'wide');
  assert.equal(interests[0].attrs['aria-pressed'],'false');
  assert.match(ids['#interest-caption'].textContent,/5 of 8 entities highlighted/);
  interests[0].events.click();
  assert.match(ids['#interest-caption'].textContent,/2 of 8 entities highlighted/);
  if(snapshot.localBenchmark){const b=snapshot.localBenchmark;
    assert.equal(b.sourceCommit,snapshot.coreCommit);
    assert.match(b.sourceBlob,/^[a-f0-9]{40}$/);
    const panel=ids['#status'].children.find(x=>x.className==='benchmark');
    assert.ok(panel);
    assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/performance.md')));
    assert.ok(panel.children.some(x=>x.textContent===b.limitations));
  }
});

test('benchmark from a different core revision is not presented',async()=>{
  const data={...snapshot,localBenchmark:{...snapshot.localBenchmark,sourceCommit:'0'.repeat(40)}};
  const {ids}=simulate({data});await flush();
  assert.ok(!ids['#status'].children.some(x=>x.className==='benchmark'));
  assert.equal(ids['#status'].children.find(x=>x.className==='roadmap').children.length,15);
});

test('historical benchmark is labeled and current checkpoint evidence renders independently',async()=>{
  const {ids}=simulate();await flush();
  const panels=ids['#status'].children.filter(x=>x.className?.includes('benchmark'));
  if(snapshot.localBenchmark?.measuredCommit&&snapshot.localBenchmark.measuredCommit!==snapshot.coreCommit){assert.ok(panels.some(p=>p.children.some(x=>x.href?.endsWith(snapshot.localBenchmark.measuredCommit))));}
  if(snapshot.localCheckpoint){const panel=panels.find(p=>p.className==='benchmark checkpoint');assert.ok(panel);assert.equal(snapshot.localCheckpoint.sourceCommit,snapshot.coreCommit);assert.ok(panel.children.some(x=>x.textContent===snapshot.localCheckpoint.limitations));assert.ok(panel.children.some(x=>x.children?.some(y=>y.href?.endsWith(snapshot.coreCommit+'/docs/checkpoints.md'))));}
});
test('mismatched checkpoint revision is not rendered',async()=>{
  const data={...snapshot,localCheckpoint:{...snapshot.localCheckpoint,sourceCommit:'0'.repeat(40)}};
  const {ids}=simulate({data});await flush();assert.ok(!ids['#status'].children.some(x=>x.className==='benchmark checkpoint'));
});

test('current paced measurements can switch layouts and remain explicit about deadline misses',async()=>{
  const {ids}=simulate();await flush();const children=ids['#status'].children;
  if(snapshot.pacedBenchmark){const panel=children.find(x=>x.className==='benchmark paced-panel');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),output=panel.children.find(x=>x.className==='paced-modes');const p99=layout=>snapshot.pacedBenchmark.modes.find(m=>m.layout===layout&&m.name==='Eager').p99Ms.toFixed(3)+' ms';assert.equal(output.children.length,3);assert.equal(group.children[0].attrs['aria-pressed'],'true');assert.equal(output.children[0].children[1].textContent,p99('Clustered'));group.children[1].events.click();assert.equal(group.children[1].attrs['aria-pressed'],'true');assert.equal(output.children[0].children[1].textContent,p99('Distributed'));assert.ok(panel.children.some(x=>x.textContent===snapshot.pacedBenchmark.limitations));}
});
test('mismatched paced data is hidden and roadmap filters are reversible',async()=>{
  const data={...snapshot,pacedBenchmark:{...snapshot.pacedBenchmark,sourceCommit:'0'.repeat(40)}};const {ids}=simulate({data});await flush();const children=ids['#status'].children;assert.ok(!children.some(x=>x.className==='benchmark paced-panel'));const filters=children.find(x=>x.className==='road-filter'),rows=children.find(x=>x.className==='roadmap');assert.equal(rows.children.length,15);filters.children[1].events.click();const code=snapshot.milestones.filter(x=>x.status==='code').length;if(code)assert.equal(rows.children.length,code);else assert.match(rows.children[0].textContent,/No milestones/);filters.children[2].events.click();const verified=snapshot.milestones.filter(x=>x.status==='verified').length;if(verified)assert.equal(rows.children.length,verified);else assert.match(rows.children[0].textContent,/No milestones/);filters.children[0].events.click();assert.equal(rows.children.length,15);assert.equal(filters.children[0].attrs['aria-pressed'],'true');
});
test('developer reading room uses only exact-revision repository sources',async()=>{
  const {ids}=simulate();await flush();const panel=ids['#status'].children.find(x=>x.className==='docs-panel');assert.ok(panel);const links=panel.children.find(x=>x.className==='docs-grid').children;assert.equal(links.length,12);assert.equal(new Set(links.map(a=>a.href)).size,links.length);for(const a of links){assert.ok(a.href.startsWith('https://github.com/Xivonaut/flaremp/blob/'+snapshot.coreCommit+'/'));assert.ok(a.href.endsWith('/'+a.children.find(c=>c.className==='docs-path').textContent));assert.ok(a.children.find(c=>c.className==='docs-scope').textContent);}
});
test('reading room topic filters stay native, labelled and revision-scoped',async()=>{
  const {ids}=simulate();await flush();const panel=ids['#status'].children.find(x=>x.className==='docs-panel'),filters=panel.children.find(x=>x.className==='docs-filter'),count=panel.children.find(x=>x.className==='docs-count'),grid=panel.children.find(x=>x.className==='docs-grid');
  assert.equal(filters.attrs.role,'group');assert.equal(count.attrs['aria-live'],'polite');assert.deepEqual(filters.children.map(x=>x.dataset.topic),['all','foundation','streaming','creator','verification']);
  for(const [i,total] of [[1,3],[2,4],[3,2],[4,3],[0,12]]){const button=filters.children[i];assert.equal(button.type,'button');button.events.click();assert.equal(grid.children.length,total);assert.equal(count.textContent,'Showing '+total+' of 12 references');assert.equal(filters.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(button.attrs['aria-pressed'],'true');if(i)assert.ok(grid.children.every(x=>x.dataset.topic===button.dataset.topic));}
  const stale='0'.repeat(40),data={...snapshot,diagnosticsEvidence:{...snapshot.diagnosticsEvidence,sourceCommit:stale},entityInspectorEvidence:{...snapshot.entityInspectorEvidence,docsBlob:'invalid'},reconnectEvidence:{...snapshot.reconnectEvidence,sourceCommit:stale},resourceEvidence:{...snapshot.resourceEvidence,sourceCommit:stale},replayEvidence:{...snapshot.replayEvidence,sourceCommit:stale}};const {ids:other}=simulate({data});await flush();const otherPanel=other['#status'].children.find(x=>x.className==='docs-panel');assert.ok(!otherPanel.children.find(x=>x.className==='docs-filter').children.some(x=>x.dataset.topic==='creator'));assert.ok(!otherPanel.children.find(x=>x.className==='docs-grid').children.some(x=>x.href.endsWith('/docs/client-presentation.md')));
  assert.match(evidenceCss,/\.docs-filter .control\{[^}]*min-height:44px/);assert.match(evidenceCss,/max-width:640px[^]*?\.docs-grid\{grid-template-columns:1fr/);
});
test('retained paced evidence is visibly historical rather than a new measurement',async()=>{
  if(!snapshot.pacedBenchmark)return;
  const earlier='1'.repeat(40),data={...snapshot,pacedBenchmark:{...snapshot.pacedBenchmark,measuredCommit:earlier}};const {ids}=simulate({data});await flush();const p=ids['#status'].children.find(x=>x.className==='benchmark paced-panel');assert.ok(p);assert.match(p.children[0].textContent,/Historical/);assert.ok(p.children.some(x=>x.href?.endsWith(earlier)));
});

test('sync stages and planned mesh toggle update their concept captions and pressed state',async()=>{
  const {ids,syncs,meshes}=simulate();await flush();for(const [i,state,caption] of [[0,'predict',/illustrative/],[1,'reconcile',/authoritative state corrects/],[2,'smooth',/visual offset that decays/],[3,'interpolate',/never advances beyond/],[4,'hold',/rather than extrapolating/]]){syncs[i].events.click();assert.equal(ids['#sync-demo'].dataset.step,state);assert.equal(syncs.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(syncs[i].attrs['aria-pressed'],'true');assert.match(ids['#sync-caption'].textContent,caption)}for(const [i,phase,owner,caption] of [[0,'a','a',/single authority/],[1,'prepare','a',/only authority until a validated cutover/],[2,'blocked','a',/interruption before cutover/],[3,'b','b',/shard B alone would be authoritative/]]){meshes[i].events.click();assert.equal(ids['#mesh-demo'].dataset.phase,phase);assert.equal(ids['#mesh-demo'].dataset.owner,owner);assert.equal(meshes.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(meshes[i].attrs['aria-pressed'],'true');assert.match(ids['#mesh-caption'].textContent,caption);assert.match(ids['#mesh-caption'].textContent,/Planned concept/);}assert.match(ids['#mesh-caption'].textContent,/No live mesh is implemented/);
});
test('cinematic sync keeps logical and display poses distinct and bounds remote playback',()=>{
  const sync=html.split('<article class="card atlas-target" id="tech-sync"')[1]?.split('</article>')[0];assert.ok(sync);assert.match(sync,/sync-cinematic/);assert.match(sync,/LOCAL FIXTURE · ILLUSTRATIVE/);assert.match(sync,/ACCEPTED STATE/);assert.match(sync,/LOCAL PRESENTATION/);assert.equal((sync.match(/data-sync=/g)||[]).length,5);assert.equal((sync.match(/aria-pressed="true"/g)||[]).length,1);assert.match(sync,/class="sync-hold"/);assert.match(sync,/Hold · no extrapolation/);assert.match(sync,new RegExp(snapshot.coreCommit+'/docs/client-presentation.md'));assert.match(sync,/id="sync-caption" class="demo-caption" aria-live="polite"/);assert.match(technologyCss,/\.sync-cinematic\[data-step="smooth"\] \.sync-smooth/);assert.match(technologyCss,/@keyframes sync-offset\{0%,15%\{transform:translateX\(0\)\}75%,100%\{transform:translateX\(-76px\)\}\}/);assert.match(technologyCss,/@keyframes sync-interval\{0%\{transform:translateX\(-68px\)\}100%\{transform:translateX\(68px\)\}\}/);assert.match(technologyCss,/\.pause-motion \.sync-cinematic \.sync-flow/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.sync-cinematic \.sync-flow/);
});
test('cinematic mesh stages remain planned with exactly one visible authority label',()=>{
  const mesh=html.split('<article class="card atlas-target" id="tech-mesh"')[1]?.split('</article>')[0];assert.ok(mesh);assert.match(mesh,/class="badge planned">Planned/);assert.match(mesh,/data-owner="a" data-phase="a"/);assert.equal((mesh.match(/data-mesh=/g)||[]).length,4);assert.equal((mesh.match(/aria-pressed="true"/g)||[]).length,1);assert.match(mesh,/id="mesh-caption" class="demo-caption" aria-live="polite"/);assert.match(mesh,/PLANNED · ONE WRITER/);assert.match(mesh,/class="mesh-interrupted"/);assert.match(mesh,new RegExp(snapshot.coreCommit+'/ROADMAP.md'));assert.equal(snapshot.milestones.find(x=>x.id==='M12').status,'planned');
  assert.match(technologyCss,/\.mesh-cinematic\[data-owner="a"\] \.mesh-token-a,\.mesh-cinematic\[data-owner="a"\] \.mesh-standby-b,\.mesh-cinematic\[data-owner="b"\] \.mesh-token-b,\.mesh-cinematic\[data-owner="b"\] \.mesh-standby-a\{visibility:visible\}/);assert.match(technologyCss,/\.mesh-cinematic\[data-phase="blocked"\] \.mesh-interrupted\{visibility:visible\}/);assert.match(technologyCss,/\.pause-motion \.mesh-cinematic \.mesh-route/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.mesh-cinematic \.mesh-route\{animation:none!important\}/);
});
test('cinematic dimension portal stays an original local visibility concept',async()=>{
  const {ids,buttons}=simulate();await flush();buttons[1].events.click();
  assert.equal(ids['#dimension-demo'].dataset.active,'b');assert.match(ids['#dimension-caption'].textContent,/separate instance lifecycle remains planned/);
  assert.match(html,/dimension-demo dimension-cinematic/);assert.match(html,/ORIGINAL CONCEPT · NOT A LIVE INSTANCE/);assert.match(html,/PRIVATE EVENT LAYER/);assert.match(html,/PUBLIC CITY LAYER/);
  assert.match(css,/@keyframes dimension-wave/);assert.match(css,/\.dimension-demo\[data-active="b"\] \.dimension-player/);assert.match(css,/\.pause-motion \.dimension-rings i/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.dimension-rings i/);
});
test('dimension city uses identical original geometry and mutually exclusive entity marker sets',async()=>{
  const world=html.split('<article class="studio atlas-target" id="tech-world"')[1]?.split('</article>')[0];assert.ok(world);
  assert.equal((world.match(/id="dimension-city-geometry"/g)||[]).length,1);
  assert.equal((world.match(/<use href="#dimension-city-geometry"\/>/g)||[]).length,2);
  assert.match(world,/dimension-entities-a[^>]*><circle/);assert.match(world,/dimension-entities-b[^>]*><path/);
  assert.match(world,/Other layer excluded/);
  assert.match(technologyCss,/\.dimension-entities\{visibility:hidden\}/);
  assert.match(technologyCss,/\.dimension-demo\[data-active="a"\] \.dimension-entities-a,\.dimension-demo\[data-active="b"\] \.dimension-entities-b\{visibility:visible\}/);
  assert.match(technologyCss,/\.dimension-demo\[data-active="planned"\] \.dimension-entities\{visibility:hidden\}/);
  assert.match(technologyCss,/\.dimension-demo\[data-active="planned"\] \.dimension-key\{display:none\}/);
  const {ids,buttons}=simulate();await flush();buttons[0].events.click();assert.match(ids['#dimension-caption'].textContent,/round markers.*not entity or performance data/);buttons[1].events.click();assert.match(ids['#dimension-caption'].textContent,/diamond markers.*not entity or performance data/);buttons[2].events.click();assert.match(ids['#dimension-caption'].textContent,/Local dimension filtering is distinct from instance creation/);
});
test('world visualization separates local dimension filtering from planned instance lifecycle',async()=>{
  const {ids,buttons}=simulate();await flush();for(const [i,key,message] of [[0,'a',/Entities in B are excluded from A/],[1,'b',/Entities in A are excluded from B/],[2,'planned',/Planned concept only/]]){buttons[i].events.click();assert.equal(ids['#dimension-demo'].dataset.active,key);assert.equal(buttons.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.match(ids['#dimension-caption'].textContent,message)}assert.match(ids['#dimension-caption'].textContent,/does not claim a functioning instance manager/);buttons[0].events.click();assert.match(ids['#dimension-caption'].textContent,/separate instance lifecycle remains planned/);
  const world=html.split('<article class="studio atlas-target" id="tech-world"')[1]?.split('</article>')[0];assert.ok(world);assert.equal((world.match(/data-dimension=/g)||[]).length,3);assert.match(world,/PLANNED · CONCEPT ONLY/);assert.match(world,/not a running instance/);assert.match(world,new RegExp(snapshot.coreCommit+'/ROADMAP.md'));assert.match(world,/id="dimension-caption" aria-live="polite"/);assert.match(snapshot.milestones.find(x=>x.id==='M06').detail,/instance lifecycle remain planned/);assert.match(technologyCss,/\.dimension-demo\[data-active="planned"\] \.instance-planned\{display:grid\}/);assert.match(technologyCss,/\.pause-motion \.instance-icon i/);assert.match(technologyCss,/prefers-reduced-motion:reduce\)\{\.instance-icon i\{animation:none!important\}/);
});
test('transport evidence distinguishes local implementation, planned adapter and dependency blocker',async()=>{
  const {ids}=simulate();await flush();if(snapshot.transportEvidence){const t=ids['#status'].children.find(x=>x.className==='benchmark transport-panel');assert.ok(t);const states=t.children.find(x=>x.className==='transport-states');assert.equal(states.children.length,3);assert.deepEqual(states.children.map(x=>x.children[0].textContent),['Code present','Planned','Blocked']);assert.ok(t.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/transport.md')));}
  const data={...snapshot,transportEvidence:{...snapshot.transportEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark transport-panel'));
});

test('resource demo separates local preflight and planned runtime',async()=>{
  const {ids,sdks}=simulate();await flush();sdks[2].events.click();assert.equal(ids['#sdk-demo'].dataset.phase,'runtime');assert.equal(sdks[2].attrs['aria-pressed'],'true');assert.match(ids['#sdk-caption'].textContent,/not available/);sdks[0].events.click();assert.equal(ids['#sdk-demo'].dataset.phase,'preflight');assert.match(ids['#sdk-caption'].textContent,/Nothing is executed or activated/);
});
test('cinematic SDK pipeline distinguishes implemented fixtures from the planned public runtime',()=>{
  assert.match(html,/sdk-demo sdk-cinematic/);assert.match(html,/INTERNAL TYPESCRIPT AUTHORING/);assert.match(html,/DATA-ONLY · BOUNDED RECORD/);assert.match(html,/COMMIT ONLY ON SUCCESS/);assert.match(html,/ISOLATED PUBLIC RUNTIME/);assert.match(html,/NOT IMPLEMENTED/);assert.match(html,/ORIGINAL CONCEPT · NOT A LIVE SDK/);
  assert.match(css,/@keyframes sdk-packet/);assert.match(css,/sdk-cinematic\[data-phase="runtime"\] \.sdk-runtime/);assert.match(css,/\.pause-motion \.sdk-cinematic \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.sdk-cinematic \*/);
});
test('resource evidence displays declared budgets and ordered metadata, never actual usage',async()=>{
  const {ids}=simulate();await flush();if(snapshot.resourceEvidence){const r=ids['#status'].children.find(x=>x.className==='benchmark resource-panel');assert.ok(r);const order=r.children.find(x=>x.className==='plan-order');assert.deepEqual(order.children.map(x=>x.textContent),snapshot.resourceEvidence.order);assert.ok(r.children.some(x=>x.textContent===snapshot.resourceEvidence.limits));assert.ok(r.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/resources.md')));}
  const data={...snapshot,resourceEvidence:{...snapshot.resourceEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark resource-panel'));
});

test('signed local fixture concept requires both trusted pin and canonical content',async()=>{
  const {ids}=simulate();await flush();const resource=ids['#status'].children.find(x=>x.className==='benchmark resource-panel'),panel=resource.children.find(x=>x.className==='signed-bundle');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),gates=panel.children.find(x=>x.className==='bundle-gates'),caption=panel.children.find(x=>x.className==='bundle-caption');
  assert.deepEqual(gates.children.map(x=>x.dataset.result),['pass','pass','pass']);group.children[1].events.click();assert.deepEqual(gates.children.map(x=>x.dataset.result),['reject','closed','closed']);assert.match(caption.textContent,/No source capture/);group.children[2].events.click();assert.deepEqual(gates.children.map(x=>x.dataset.result),['pass','reject','closed']);assert.match(caption.textContent,/Staging is refused/);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);group.children[0].events.click();assert.match(caption.textContent,/not native activation/);
  const b=snapshot.signedBundleEvidence;assert.deepEqual([b.tests,b.samples,b.files,b.sourceBytes,b.payloadBytes,b.p50Ms,b.p95Ms,b.p99Ms],[4,100,3,548,298,.288,.540,1.156]);assert.ok(panel.children.some(x=>x.textContent===b.limits));assert.ok(panel.children.find(x=>x.className==='source-links').children.some(x=>x.href.endsWith(snapshot.coreCommit+'/docs/sdk.md')));
  for(const invalid of [{...b,sourceCommit:'0'.repeat(40)},{...b,p99Ms:-1},{...b,format:'unknown'},{...b,p50Ms:5}]){const {ids:stale}=simulate({data:{...snapshot,signedBundleEvidence:invalid}});await flush();assert.ok(!stale['#status'].children.find(x=>x.className==='benchmark resource-panel').children.some(x=>x.className==='signed-bundle'));}
  assert.match(evidenceCss,/@keyframes bundle-signal/);assert.match(evidenceCss,/\.pause-motion \.bundle-gate::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.bundle-gate::before/);
});

test('signed local selection keeps prepared, selected and highest promoted revisions distinct',async()=>{
  const {ids}=simulate();await flush();const resource=ids['#status'].children.find(x=>x.className==='benchmark resource-panel'),panel=resource.children.find(x=>x.className==='signed-bundle revision-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),states=panel.children.find(x=>x.className==='revision-states'),caption=panel.children.find(x=>x.className==='revision-caption');
  for(const [i,name,values] of [[0,'prepare',['R1','R2','R1']],[1,'promote',['R2','None','R2']],[2,'reject',['R1','R2','R1']],[3,'rollback',['R1','None','R2']]]){group.children[i].events.click();assert.equal(states.dataset.scenario,name);assert.deepEqual(states.children.map(x=>x.children[1].textContent),values);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(group.children[i].attrs['aria-pressed'],'true');if(name==='reject')assert.equal(states.children[1].dataset.result,'reject');}
  assert.match(caption.textContent,/No running service is restarted/);assert.equal(caption.attrs['aria-live'],'polite');const r=snapshot.signedRevisionEvidence;assert.deepEqual([r.tests,r.maxStages,r.stages,r.promotedRevision,r.rollbackRevision,r.highestPromoted,r.auditEvents,r.rollbackMs],[3,16,2,2,1,2,5,.538]);assert.ok(panel.children.some(x=>x.textContent===r.limits));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/sdk.md')));
  for(const invalid of [{...r,sourceCommit:'0'.repeat(40)},{...r,stages:17},{...r,highestPromoted:1},{...r,rollbackRevision:2},{...r,rollbackMs:-1}]){const {ids:stale}=simulate({data:{...snapshot,signedRevisionEvidence:invalid}});await flush();assert.ok(!stale['#status'].children.find(x=>x.className==='benchmark resource-panel').children.some(x=>x.className==='signed-bundle revision-story'));}
  assert.match(evidenceCss,/\.pause-motion \.revision-state::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.revision-state::after/);
});

test('manual signed checkpoint restore requires independent trust and retains high-water',async()=>{
  const {ids}=simulate();await flush();const resource=ids['#status'].children.find(x=>x.className==='benchmark resource-panel'),panel=resource.children.find(x=>x.className==='signed-bundle checkpoint-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='checkpoint-scene'),caption=panel.children.find(x=>x.className==='checkpoint-caption');
  for(const [i,state,results,selection] of [[0,'save',['pass','pass','hold'],'Current R2'],[1,'restore',['pass','pass','pass'],'Restored R2'],[2,'refuse',['hold','reject','closed'],'No new owner'],[3,'rollback',['pass','pass','pass'],'Selected R1']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,state);assert.deepEqual(scene.children.map(x=>x.dataset.result),results);assert.equal(scene.children[2].children[2].textContent,selection);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(group.children[i].attrs['aria-pressed'],'true');assert.ok(scene.children.every(x=>x.children[0].attrs['aria-hidden']==='true'));if(state==='refuse')assert.match(caption.textContent,/Restore is refused/);}
  assert.match(caption.textContent,/highest promoted revision remains R2/);assert.match(caption.textContent,/No running service is restarted/);assert.equal(caption.attrs['aria-live'],'polite');const c=snapshot.signedCheckpointEvidence;assert.deepEqual([c.tests,c.format,c.bytes,c.maxBytes,c.stages,c.restoredRevision,c.rollbackRevision,c.highestPromoted,c.auditEvents,c.saveMs,c.restoreMs,c.rollbackMs],[3,1,590,8192,2,2,1,2,5,1.426,1.191,.344]);assert.ok(panel.children.some(x=>x.textContent===c.limits));assert.ok(panel.children.find(x=>x.className==='source-links').children.some(x=>x.href.endsWith(snapshot.coreCommit+'/docs/sdk.md')));
  for(const invalid of [{...c,sourceCommit:'0'.repeat(40)},{...c,bytes:8193},{...c,format:2},{...c,highestPromoted:1},{...c,rollbackRevision:2},{...c,restoreMs:-1}]){const {ids:stale}=simulate({data:{...snapshot,signedCheckpointEvidence:invalid}});await flush();assert.ok(!stale['#status'].children.find(x=>x.className==='benchmark resource-panel').children.some(x=>x.className==='signed-bundle checkpoint-story'));}
  assert.match(evidenceCss,/@keyframes checkpoint-vault/);assert.match(evidenceCss,/\.pause-motion \.checkpoint-node::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.checkpoint-node::before/);assert.match(evidenceCss,/max-width:760px\)\{\.checkpoint-scene\{grid-template-columns:1fr\}/);
});

test('bounded local lifecycle is separate from preflight and planned script engine',async()=>{
  const {ids,sdks}=simulate();await flush();sdks[1].events.click();assert.equal(ids['#sdk-demo'].dataset.phase,'lifecycle');assert.equal(sdks[1].attrs['aria-pressed'],'true');assert.match(ids['#sdk-caption'].textContent,/not a general script engine/);
  if(snapshot.lifecycleEvidence){const panel=ids['#status'].children.find(x=>x.className==='benchmark lifecycle-panel');assert.ok(panel);assert.ok(panel.children.some(x=>x.textContent===snapshot.lifecycleEvidence.limits));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/resources.md')));}
  const {ids:stale}=simulate({data:{...snapshot,lifecycleEvidence:{...snapshot.lifecycleEvidence,sourceCommit:'0'.repeat(40)}}});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark lifecycle-panel'));
});
test('dashboard section links target only actually rendered sections',async()=>{
  const {ids}=simulate();await flush();const children=ids['#status'].children,jump=children.find(x=>x.className==='status-jump');assert.ok(jump);
  assert.equal(jump.id,'section-directory');assert.equal(jump.attrs.tabindex,'-1');assert.equal(jump.attrs['aria-labelledby'],'section-directory-title');assert.equal(jump.children[0].children[0].id,'section-directory-title');
  const groups=jump.children.find(x=>x.className==='directory-grid').children;assert.deepEqual(groups.map(x=>x.dataset.topic),['stream','client','creator','accept']);
  const links=groups.flatMap(x=>{assert.equal(x.attrs['aria-labelledby'],x.children[0].id);return x.children.slice(1)});
  assert.equal(links.length,17);assert.equal(new Set(links.map(x=>x.href)).size,links.length);
  for(const link of links){const target=children.find(x=>'#'+x.id===link.href);assert.ok(target);assert.equal(target.attrs.tabindex,'-1');if(target.id!=='section-roadmap')assert.equal(target.children.at(-1).href,'#section-directory')}
  assert.equal(children.at(-1).href,'#section-directory');
  const data={...snapshot,assetEvidence:null,pacedBenchmark:null,transportEvidence:null};const {ids:partial}=simulate({data});await flush();const partialLinks=partial['#status'].children.find(x=>x.id==='section-directory').children.find(x=>x.className==='directory-grid').children.flatMap(x=>x.children.slice(1));assert.ok(!partialLinks.some(x=>['#section-assets','#section-paced','#section-transport'].includes(x.href)));assert.ok(partialLinks.some(x=>x.href==='#section-roadmap'));
  const {ids:missing}=simulate({failure:true});await flush();assert.ok(!missing['#status'].children.some(x=>x.id==='section-directory'));
  assert.match(technologyCss,/\.directory-grid\{display:grid;grid-template-columns:repeat\(2,minmax\(0,1fr\)\)/);assert.match(technologyCss,/max-width:700px\)\{\.directory-grid\{grid-template-columns:1fr\}/);assert.match(technologyCss,/\.directory-return:focus-visible/);
});

test('milestone constellation reflects saved counts and synchronizes native status controls without treating code as verification',async()=>{
  const {ids,fetches}=simulate();await flush();const children=ids['#status'].children,filters=children.find(x=>x.className==='road-filter'),map=children.find(x=>x.className==='road-status-map'),grid=map.children[1],rows=children.find(x=>x.className==='roadmap'),caption=children.find(x=>x.className==='filter-label');
  assert.match(map.children[0].children[1].textContent,/not a completion percentage.*not verified/);assert.equal(grid.attrs['aria-hidden'],'true');assert.equal(grid.children.length,15);
  assert.deepEqual(filters.children.map(x=>[x.dataset.filter,x.children[0].textContent]),[['all','15'],['code','11'],['verified','0'],['planned','3'],['conditional','1']]);
  assert.deepEqual(grid.children.map(x=>[x.children[1].textContent,x.dataset.status]),snapshot.milestones.map(x=>[x.id,x.status]));
  for(const button of filters.children){button.events.click();const key=button.dataset.filter;const count=snapshot.milestones.filter(x=>key==='all'||x.status===key).length;assert.equal(grid.children.filter(x=>x.dataset.match==='true').length,count);assert.equal(filters.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(button.attrs['aria-pressed'],'true');assert.equal(caption.textContent,'Showing '+count+' of 15 milestones');assert.equal(rows.children.length,count||1);if(!count)assert.match(rows.children[0].textContent,/No milestones/)}
  assert.equal(fetches.length,1);assert.match(evidenceCss,/\.road-map-grid\{display:grid;grid-template-columns:repeat\(5,minmax\(0,1fr\)\)/);assert.match(evidenceCss,/max-width:420px\)\{\.road-map-grid\{grid-template-columns:repeat\(2,minmax\(0,1fr\)\)/);assert.match(evidenceCss,/\.pause-motion \.road-map-tile/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.road-map-tile/);
});

test('evidence directory search and topics combine locally without dropping rendered destinations',async()=>{
  const {ids,fetches}=simulate();await flush();const children=ids['#status'].children,jump=children.find(x=>x.id==='section-directory'),grid=jump.children.find(x=>x.className==='directory-grid'),toolbar=jump.children.find(x=>x.className==='directory-toolbar'),[row,filters,count]=toolbar.children,[label,input,clear]=row.children;const links=()=>grid.children.flatMap(g=>g.children.slice(1)).map(a=>a.href);const topic=key=>filters.children.find(b=>b.dataset.directoryTopic===key);assert.equal(label.attrs.for,input.id);assert.equal(input.type,'search');assert.equal(input.maxLength,100);assert.equal(count.attrs['aria-live'],'polite');assert.equal(count.textContent,'Showing 17 of 17 saved sections');
  topic('client').events.click();assert.equal(grid.children.length,1);assert.equal(links().length,5);assert.equal(topic('client').attrs['aria-pressed'],'true');input.value='  VOICE  ';input.events.input();assert.deepEqual(links(),['#section-voice']);assert.equal(count.textContent,'Showing 1 of 17 saved sections');topic('stream').events.click();assert.equal(links().length,0);assert.match(count.textContent,/No matching sections/);assert.ok(children.some(x=>x.id==='section-voice'));clear.events.click();assert.equal(input.value,'');assert.equal(links().length,5);assert.equal(topic('stream').attrs['aria-pressed'],'true');topic('all').events.click();input.value='resource inspector';input.events.input();assert.deepEqual(links(),['#section-inspector']);clear.events.click();assert.equal(links().length,17);assert.equal(filters.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(fetches.length,1);
  assert.match(technologyCss,/\.directory-search input:focus-visible/);assert.match(technologyCss,/\.directory-grid:empty\{display:none\}/);
});

test('moving the player updates streaming radius, accessible state and geometry-consistent counts',async()=>{
  const {ids,interests,positions}=simulate();await flush();
  const circles=[...html.matchAll(/<circle class="map-entity([^"]*)" cx="(\d+)" cy="(\d+)"/g)].map(m=>({classes:m[1].trim().split(/\s+/),x:+m[2],y:+m[3]}));
  assert.equal(circles.length,8);
  for(const [i,name,x,y] of [[0,'downtown',140,90],[1,'west',55,55]]){
    positions[i].events.click();assert.equal(ids['#interest-demo'].dataset.position,name);
    assert.equal(positions[i].attrs['aria-pressed'],'true');assert.equal(positions[1-i].attrs['aria-pressed'],'false');
    for(const [j,range,r] of [[0,'near',43],[1,'wide',80]]){
      interests[j].events.click();
      const relevant=circles.filter(c=>c.classes.includes(name+'-near')||(range==='wide'&&c.classes.includes(name+'-wide')));
      assert.deepEqual(relevant,circles.filter(c=>Math.hypot(c.x-x,c.y-y)<=r));
      assert.ok(ids['#interest-caption'].textContent.includes(relevant.length+' of 8 entities highlighted'));
      assert.equal(ids['#interest-demo'].dataset.range,range);
    }
  }
});

test('configured host evidence shows documented local runs, never arbitrary mod support',async()=>{
  if(!snapshot.lifecycleEvidence?.hostProfile)return;
  const {ids}=simulate();await flush();
  const lifecycle=ids['#status'].children.find(x=>x.className==='benchmark lifecycle-panel');
  const host=lifecycle.children.find(x=>x.className==='host-evidence');assert.ok(host);
  const profile=host.children.find(x=>x.className==='host-profile-grid');assert.equal(profile.children.length,2);
  assert.equal(profile.children[0].children[0].textContent,snapshot.lifecycleEvidence.hostProfile.p99Dense.map(v=>v.toFixed(3)).join(' / ')+' ms');
  assert.ok(host.children.some(x=>x.href?.endsWith(snapshot.lifecycleEvidence.hostProfile.measuredCommit)));
  assert.ok(host.children.some(x=>x.textContent===snapshot.lifecycleEvidence.hostProfile.limitations));
  assert.ok(host.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/performance.md')));
  const data={...snapshot,lifecycleEvidence:{...snapshot.lifecycleEvidence,hostProfile:{...snapshot.lifecycleEvidence.hostProfile,p99Dense:[-1,3]}}};
  const {ids:bad}=simulate({data});await flush();const badHost=bad['#status'].children.find(x=>x.className==='benchmark lifecycle-panel').children.find(x=>x.className==='host-evidence');
  assert.ok(!badHost.children.some(x=>x.className==='host-profile-grid'));
  const historical={...snapshot,lifecycleEvidence:{...snapshot.lifecycleEvidence,hostProfile:{...snapshot.lifecycleEvidence.hostProfile,measuredCommit:'1'.repeat(40)}}};const {ids:old}=simulate({data:historical});await flush();const oldHost=old['#status'].children.find(x=>x.className==='benchmark lifecycle-panel').children.find(x=>x.className==='host-evidence');assert.ok(oldHost.children.some(x=>x.textContent?.includes('Historical local measurement')));
});

test('version concept separates exact matching, mismatch and unsupported future activation',async()=>{
  const {ids,versions,versionValues}=simulate();await flush();
  versions[1].events.click();assert.equal(ids['#version-demo'].dataset.choice,'conflict');
  assert.equal(ids['#version-result'].textContent,'CONFLICT · PLAN REJECTED');
  assert.equal(ids['.version-dependency'].textContent,'2.0.0');assert.ok(versionValues.every(x=>x.textContent==='1.0.0'));
  assert.equal(versions[1].attrs['aria-pressed'],'true');assert.equal(versions[0].attrs['aria-pressed'],'false');
  versions[2].events.click();assert.equal(ids['#version-result'].textContent,'MATCH · METADATA ONLY');assert.ok(versionValues.every(x=>x.textContent==='2.0.0'));assert.match(ids['#version-caption'].textContent,/activation is not available/);
  versions[0].events.click();assert.equal(ids['#version-demo'].dataset.choice,'match');assert.match(ids['#version-caption'].textContent,/executes nothing/);
});

test('metadata format 2 regression is separately dated and rejects invalid samples',async()=>{
  const b=snapshot.lifecycleEvidence?.hostProfile;if(!b?.regression)return;
  const {ids}=simulate();await flush();
  const host=ids['#status'].children.find(x=>x.className==='benchmark lifecycle-panel').children.find(x=>x.className==='host-evidence');
  const reg=host.children.find(x=>x.className==='host-regression');assert.ok(reg);
  assert.ok(reg.children.some(x=>x.href?.endsWith(b.regression.measuredCommit)));
  assert.equal(reg.children.find(x=>x.className==='host-profile-grid').children[0].children[0].textContent,b.regression.p99Dense.toFixed(3)+' ms');
  const data={...snapshot,lifecycleEvidence:{...snapshot.lifecycleEvidence,hostProfile:{...b,regression:{...b.regression,p99Dense:-1}}}};
  const {ids:bad}=simulate({data});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark lifecycle-panel').children.find(x=>x.className==='host-evidence').children.some(x=>x.className==='host-regression'));
});

test('placeholder lifecycle distinguishes local preparation from production asset streaming',()=>{
  assert.match(html,/CLIENT PLACEHOLDER LIFECYCLE/);
  assert.match(html,/ONLY CURRENT WORK ACTIVATES/);
  assert.match(html,/not asset downloading, engine integration or an FPS measurement/);
  assert.match(html,/Actual asset files and renderer are not involved/);
});

test('asset flow concept changes stages without pretending to download game content',async()=>{
  const {ids,assetStages}=simulate();await flush();
  assetStages[1].events.click();assert.equal(ids['#asset-stage'].dataset.stage,'verify');assert.equal(assetStages[1].attrs['aria-pressed'],'true');assert.equal(assetStages[0].attrs['aria-pressed'],'false');assert.match(ids['#asset-caption'].textContent,/not publisher authentication or a signature/);
  assetStages[2].events.click();assert.equal(ids['#asset-stage'].dataset.stage,'cache');assert.match(ids['#asset-caption'].textContent,/24 of 24 warm-cache hits/);
  assetStages[3].events.click();assert.equal(ids['#asset-stage'].dataset.stage,'audit');assert.equal(assetStages[3].attrs['aria-pressed'],'true');assert.match(ids['#asset-caption'].textContent,/eight known unique entries were observed as verified/);assert.match(ids['#asset-caption'].textContent,/does not scan, repair or grant activation/);
  assetStages[4].events.click();assert.equal(ids['#asset-stage'].dataset.stage,'signature');assert.equal(assetStages[4].attrs['aria-pressed'],'true');assert.equal(assetStages[3].attrs['aria-pressed'],'false');assert.match(ids['#asset-caption'].textContent,/exact 714-byte canonical catalog/);assert.match(ids['#asset-caption'].textContent,/fresh SHA-256 read/);assert.match(ids['#asset-caption'].textContent,/no execution or update authority/);
  assert.match(html,/Move the bytes\./);assert.match(html,/Verify the truth\./);assert.match(html,/16 KiB/);assert.match(html,/24 \/ 24 WARM HITS/);assert.match(html,/8 \/ 8 VERIFIED/);assert.match(html,/CATALOG SIGNATURE VALID/);assert.match(html,/CONTENT REHASH STILL REQUIRED/);assert.match(html,/NO SOCKET · NO DOWNLOAD · NO GAME ASSETS/);
  assert.match(css,/@keyframes asset-chunk/);assert.match(css,/@keyframes asset-sign/);assert.match(css,/\.asset-stage\[data-stage="verify"\]/);assert.match(css,/\.asset-stage\[data-stage="cache"\]/);assert.match(css,/\.asset-stage\[data-stage="audit"\]/);assert.match(css,/\.asset-stage\[data-stage="signature"\]/);assert.match(css,/\.pause-motion \.asset-stage \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.asset-stage \*/);
});

test('framed original assets illustrate missing coverage, duplicate, explicit retry and verification separately',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle framed-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='framed-scene'),tiles=scene.children[0],output=scene.children[1],caption=panel.children.find(x=>x.className==='framed-caption');assert.equal(tiles.attrs['aria-hidden'],'true');
  for(const [i,state,missing,duplicate,retry,verified,label] of [[0,'gap',1,0,0,0,'Incomplete'],[1,'duplicate',1,1,0,0,'Still incomplete'],[2,'retry',0,0,1,0,'Ready to verify'],[3,'verified',0,0,0,32,'Verified']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,state);assert.equal(tiles.children.length,32);for(const [k,n] of [['gap',missing],['duplicate',duplicate],['retried',retry],['verified',verified]])assert.equal(tiles.children.filter(x=>x.dataset.state===k).length,n);assert.equal(output.children[1].textContent,label);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.equal(group.children[i].attrs['aria-pressed'],'true');}assert.match(caption.textContent,/No native activation or actual network transfer/);assert.equal(caption.attrs['aria-live'],'polite');
  const f=snapshot.assetEvidence.framing;assert.deepEqual([f.tests,f.assets,f.uniqueFrames,f.payloadBytes,f.uniqueEncodedBytes,f.envelopeBytes,f.deliveredEncodedBytes,f.omissions,f.duplicates,f.explicitRetries,f.verifiedAssets,f.finalReservedBytes,f.p99Ms],[4,8,256,4194304,4203264,8960,4334616,8,8,8,8,0,4.826]);assert.ok(panel.children.some(x=>x.textContent===f.limitations));
  for(const invalid of [{...f,uniqueFrames:257},{...f,envelopeBytes:1},{...f,explicitRetries:7},{...f,p99Ms:-1},{...f,finalReservedBytes:1}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,framing:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle framed-story'));}
  assert.match(evidenceCss,/@keyframes framed-arrive/);assert.match(evidenceCss,/\.pause-motion \.framed-tile/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.framed-tile/);assert.match(evidenceCss,/max-width:760px\)\{\.framed-scene\{grid-template-columns:1fr\}/);
});

test('budgeted local batches show aggregate coverage separately from verified completion',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle batch-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='batch-scene'),lanes=scene.children[0],readout=scene.children[1],caption=panel.children.find(x=>x.className==='batch-caption');assert.equal(lanes.children.length,4);assert.equal(lanes.attrs['aria-hidden'],'true');
  for(const [i,state,count,result] of [[0,'plan',0,'Waiting for data'],[1,'omit',243,'Missing 13'],[2,'recover',256,'Complete coverage'],[3,'verify',256,'Verified 8 / 8']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,state);assert.equal(readout.children[1].textContent,count+' / 256');assert.equal(readout.children[2].children[0].style.width,100*count/256+'%');assert.equal(readout.children[3].textContent,result);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(state==='omit')assert.match(caption.textContent,/5\.078%.*not measured packet loss/);if(state==='recover')assert.match(caption.textContent,/not content verification/);}assert.match(caption.textContent,/returned to zero/);assert.equal(caption.attrs['aria-live'],'polite');
  const f=snapshot.assetEvidence.batch;assert.deepEqual([f.tests,f.assets,f.concurrentTransfers,f.firstAttemptFrames,f.omittedFrames,f.recoveredFrames,f.batches,f.generatedBytes,f.omittedBytes,f.deliveredBytes,f.observedBatchMaxBytes,f.configuredBatchCapBytes,f.peakReservedPayloadBytes,f.finalReservedBytes],[4,8,4,256,13,13,72,4416711,213447,4203264,65676,65824,2097152,0]);assert.deepEqual(f.runs.map(x=>x.p99Ms),[.476,5.087]);assert.ok(panel.children.some(x=>x.textContent===f.limitations));assert.equal(panel.children.find(x=>x.className==='batch-budget').children[1].textContent,'65,676 / 65,824');
  for(const invalid of [{...f,recoveredFrames:12},{...f,observedBatchMaxBytes:65825},{...f,generatedBytes:123},{...f,firstAttemptFrames:257},{...f,finalReservedBytes:1},{...f,runs:[{p50Ms:1,p95Ms:0,p99Ms:2},f.runs[1]]}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,batch:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle batch-story'));}
  assert.match(evidenceCss,/@keyframes batch-flow/);assert.match(evidenceCss,/\.pause-motion \.batch-lane i::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.batch-lane i::after/);assert.match(evidenceCss,/max-width:760px\)\{\.batch-scene\{grid-template-columns:1fr\}/);
});

test('serial cache concept separates incomplete, verified, warm, cancelled and corrupt states',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle cache-flow-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='cache-flow-scene'),cards=scene.children[0],caption=panel.children.find(x=>x.className==='cache-flow-caption');
  for(const [i,state,results,cache] of [[0,'miss',['active','hold','closed'],'No publication'],[1,'partial',['active','hold','closed'],'No publication'],[2,'publish',['pass','pass','pass'],'Verified stored'],[3,'hit',['closed','pass','pass'],'Verified hit'],[4,'cancel',['closed','hold','closed'],'No publication'],[5,'corrupt',['closed','reject','reject'],'Not replaced']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,state);assert.deepEqual(cards.children.map(x=>x.dataset.result),results);assert.equal(cards.children[2].children[2].textContent,cache);assert.ok(cards.children.every(x=>x.children[0].attrs['aria-hidden']==='true'));assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(state==='hit')assert.match(caption.textContent,/24\/24 hits with no transfer frames/);if(state==='partial')assert.match(caption.textContent,/keeps the current valid progress/);if(state==='cancel')assert.match(caption.textContent,/valid content is retained/);}assert.match(caption.textContent,/not silently replaced/);assert.equal(caption.attrs['aria-live'],'polite');
  const c=snapshot.assetEvidence.framedCache;assert.deepEqual([c.tests,c.assets,c.maxConcurrentTransfers,c.reservationCapBytes,c.coldPublications,c.coldFrames,c.coldEncodedBytes,c.warmHits,c.warmAttempts,c.warmFrames,c.auditVerifiedBytes,c.finalReservedBytes],[5,8,1,2097152,8,256,4203264,24,24,0,4194304,0]);assert.deepEqual(c.runs.map(r=>[r.cold.p99Ms,r.warm.p99Ms]),[[8.930,2.696],[11.160,1.745]]);assert.ok(panel.children.some(x=>x.textContent===c.limitations));
  for(const invalid of [{...c,warmFrames:1},{...c,warmHits:23},{...c,maxConcurrentTransfers:2},{...c,coldFrames:257},{...c,finalReservedBytes:1},{...c,runs:[null,c.runs[1]]}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,framedCache:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle cache-flow-story'));}
  assert.match(evidenceCss,/@keyframes cache-flow-rail/);assert.match(evidenceCss,/\.pause-motion \.cache-flow-card::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.cache-flow-card::after/);assert.match(evidenceCss,/max-width:760px\)\{\.cache-flow-cards\{grid-template-columns:1fr\}/);
});

test('opt-in framed pipeline keeps direct default separate from original settled views',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle framed-pipeline-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='pipeline-view'),towers=scene.children[0],summary=scene.children[1],caption=panel.children.find(x=>x.className==='pipeline-caption');assert.equal(towers.attrs['aria-hidden'],'true');
  for(const [i,state,count,label,payload] of [[0,'direct',0,'Not profiled here','No comparative direct measurement'],[1,'first',8,'8 of 32 ready','4 MiB logical payload'],[2,'cold',32,'32 of 32 ready','4 MiB logical payload'],[3,'warm',32,'32 of 32 ready','4 MiB logical payload'],[4,'release',0,'0 of 32 ready','0 MiB logical payload']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,state);assert.equal(towers.children.length,8);assert.ok(towers.children.every(x=>x.children[1].children.length===4));assert.equal(towers.children.flatMap(x=>x.children[1].children).filter(x=>x.dataset.ready==='true').length,count);assert.equal(summary.children[1].textContent,label);assert.equal(summary.children[2].textContent,payload);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(state==='direct')assert.match(caption.textContent,/default-path illustration/);if(state==='warm')assert.match(caption.textContent,/source paths intentionally absent/);}assert.match(caption.textContent,/zero final reservations/);assert.equal(caption.attrs['aria-live'],'polite');
  const p=snapshot.assetEvidence.framedPipeline;assert.deepEqual([p.tests,p.assets,p.assetBytes,p.slots,p.referencesPerContent,p.startsPerStep,p.steps,p.maxBatchBytes,p.maxBatchFrames,p.coldReady,p.warmReady,p.peakLogicalBytes,p.finalReservedBytes,p.warmSourcesAbsent],[4,8,524288,32,4,8,4,65824,4,32,32,4194304,0,true]);assert.deepEqual([p.cold.p99Ms,p.warm.p99Ms,p.cold.convergenceMs,p.warm.convergenceMs],[109.701,23.608,125.730,40.040]);assert.ok(panel.children.some(x=>x.textContent===p.limitations));
  for(const invalid of [{...p,slots:33},{...p,steps:5},{...p,maxBatchBytes:65825},{...p,defaultBackend:'framed'},{...p,warmSourcesAbsent:false},{...p,finalReservedBytes:1},{...p,cold:null}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,framedPipeline:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle framed-pipeline-story'));}
  assert.match(evidenceCss,/@keyframes pipeline-illumination/);assert.match(evidenceCss,/\.pause-motion \.pipeline-cells i::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.pipeline-cells i::after/);assert.match(evidenceCss,/max-width:900px\)\{\.pipeline-view\{grid-template-columns:1fr\}/);
});

test('physical resource diagnostics distinguish local outcomes and independent timing windows',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle resource-diagnostics-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='resource-diagnostics-scene'),readout=scene.children[0],rows=scene.children[1].children.slice(1),caption=panel.children.find(x=>x.className==='resource-diagnostics-caption'),d=snapshot.assetEvidence.resourceDiagnostics;
  assert.equal(d.measuredCommit,'4327a70a4deaaaf3e573248e52756b08bbd8500d');assert.match(panel.children[0].textContent,/Historical/);assert.deepEqual([d.tests,d.slots,d.contents,d.physicalJobs,d.deliveredBytes,d.peakJobs,d.peakReservedBytes,d.windowSamples,d.samplesPerMode,d.finalReservedBytes],[3,32,8,8,4194304,8,4194304,128,8,0]);
  for(const [i,key,origin,frames,bytes,queue,service] of [[0,'cold','8 source loads · 0 verified cache hits','256 accepted local frames','4,203,264 encoded bytes','68.968 ms','16.890 ms'],[1,'warm','0 source loads · 8 verified cache hits','0 accepted local frames','0 encoded bytes','22.927 ms','7.187 ms']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,key);assert.equal(readout.children[1].textContent,'8 successful jobs');assert.deepEqual(readout.children.slice(2).map(x=>x.textContent),[origin,frames,bytes]);assert.deepEqual(rows.map(x=>x.children[1].textContent),[queue,service]);assert.ok(rows.every(x=>x.children[2].attrs['aria-hidden']==='true'));assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.match(caption.textContent,/eight observations each/);assert.ok(rows.every(x=>parseFloat(x.children[2].children[0].style.width)<=100));}
  assert.equal(caption.attrs['aria-live'],'polite');assert.match(d.limitations,/not additive/);assert.ok(panel.children.some(x=>x.textContent===d.limitations));assert.ok(panel.children.some(x=>x.href?.includes(d.measuredCommit+'/docs/performance.md')));
  for(const invalid of [{...d,measuredCommit:'unknown'},{...d,physicalJobs:32},{...d,windowSamples:129},{...d,samplesPerMode:128},{...d,cold:{...d.cold,encodedBytes:1}},{...d,warm:{...d.warm,frames:1}},{...d,finalReservedBytes:1},{...d,cold:{...d.cold,service:{p50Ms:10,p95Ms:1,p99Ms:3}}}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,resourceDiagnostics:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle resource-diagnostics-story'));}
  const {ids:historical}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,resourceDiagnostics:{...d,measuredCommit:'95a9c347e3ddda2887e25ea2c0970b93b632704e'}}}});await flush();const old=historical['#status'].children.find(x=>x.className==='benchmark asset-panel').children.find(x=>x.className==='signed-bundle resource-diagnostics-story');assert.match(old.children[0].textContent,/Historical/);
  assert.match(evidenceCss,/@keyframes resource-diagnostics-scan/);assert.match(evidenceCss,/\.pause-motion \.resource-diagnostics-readout::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.resource-diagnostics-readout::before/);assert.match(evidenceCss,/max-width:760px\)\{\.resource-diagnostics-scene\{grid-template-columns:1fr\}/);
});

test('versioned local resource readout separates selected terminal and JSON fields from planned inspector',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle resource-readout-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='switcher'),scene=panel.children.find(x=>x.className==='resource-readout-scene'),art=scene.children[0],card=scene.children[1],caption=panel.children.find(x=>x.className==='resource-readout-caption'),r=snapshot.assetEvidence.resourceReadout;
  assert.equal(r.measuredCommit,'b80bce8b0ce6deedde1aa1ccfa23152bb402ff12');assert.match(panel.children[0].textContent,/Historical/);assert.deepEqual([r.tests,r.schemaVersion,r.assetBytes,r.slots,r.physicalJobs,r.localFrames,r.encodedBytes,r.activeJobs,r.queuedJobs,r.timingSamplesPerMode],[3,1,32768,2,1,2,32832,0,0,1]);assert.equal(art.attrs['aria-hidden'],'true');assert.equal(art.children[1].children.length,2);
  for(const [i,key] of [[0,'terminal'],[1,'json'],[2,'planned']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(key==='terminal'){assert.match(card.children[1].textContent,/2 desired \/ 2 verified references/);assert.match(card.children[2].textContent,/7\.629 ms/);}else if(key==='json'){assert.deepEqual(JSON.parse(card.children[1].textContent),{schemaVersion:1,scope:'local-synthetic',visibility:{desired:2,ready:2},jobs:{localLoads:1,current:{active:0,queued:0},frames:{acceptedFrames:2,encodedBytes:32832}}});assert.match(card.children[2].textContent,/6\.233 ms/);assert.match(caption.textContent,/selected excerpt/);}else{assert.match(card.children[1].textContent,/Native presentation\s+pending/);assert.doesNotMatch(card.children[1].textContent,/32,832|\d+ ms/);assert.match(card.children[2].textContent,/No measured or live values/);}}
  assert.equal(caption.attrs['aria-live'],'polite');assert.ok(panel.children.some(x=>x.textContent===r.limitations));assert.ok(panel.children.some(x=>x.href?.includes(r.measuredCommit+'/docs/asset-streaming.md')));
  for(const invalid of [{...r,measuredCommit:'invalid'},{...r,schemaVersion:2},{...r,scopeId:'live'},{...r,slots:1},{...r,encodedBytes:32768},{...r,activeJobs:1},{...r,timingSamplesPerMode:2},{...r,terminalServiceMs:-1},{...r,ciFormats:['terminal']}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,resourceReadout:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle resource-readout-story'));}
  assert.match(evidenceCss,/@keyframes resource-readout-glow/);assert.match(evidenceCss,/\.pause-motion \.resource-readout-refs>span::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.resource-readout-refs>span::before/);assert.match(evidenceCss,/max-width:760px\)\{\.resource-readout-scene\{grid-template-columns:1fr\}/);assert.match(evidenceCss,/\[data-scenario="planned"\] \.resource-readout-art\{display:none\}/);
});

test('known-catalog preflight separates advisory admission from verified local fixture outcome',async()=>{
  const getPanel=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel').children.find(x=>x.className==='signed-bundle cache-capacity-story');const {ids}=simulate();await flush();const panel=getPanel(ids),c=snapshot.assetEvidence.cacheCapacity,group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='capacity-scene'),rack=scene.children[0],meter=scene.children[1],caption=panel.children.find(x=>x.className==='capacity-caption');
  assert.equal(c.measuredCommit,'a2198b2e287ab31c06ed6ae730fdd9177152e2b0');assert.match(panel.children[0].textContent,/Historical/);assert.deepEqual([c.tests,c.assets,c.assetBytes,c.capBytes,c.ready,c.rejected,c.knownBytes,c.verifiedBytes,c.availableBytes,c.finalReservedBytes,c.preflightDenied,c.acceptedFrames,c.encodedBytes,c.settlementMs],[3,8,524288,2097152,4,4,2097152,2097152,0,0,4,128,2101632,39.098]);
  assert.equal(rack.attrs['aria-hidden'],'true');assert.equal(rack.children.length,8);assert.equal(scene.dataset.state,'settled');assert.equal(meter.children[1].textContent,'2 / 2 MiB verified');assert.deepEqual(rack.children.map(x=>x.dataset.result),['verified','verified','verified','verified','rejected','rejected','rejected','rejected']);
  group.children[0].events.click();assert.equal(scene.dataset.state,'demand');assert.equal(meter.children[1].textContent,'4 MiB requested');assert.ok(rack.children.every(x=>x.dataset.result==='requested'));assert.match(caption.textContent,/does not mean loaded or verified/);
  group.children[1].events.click();assert.equal(scene.dataset.state,'preflight');assert.equal(meter.children[1].textContent,'4 denied early');assert.deepEqual(rack.children.map(x=>x.dataset.result),['candidate','candidate','candidate','candidate','rejected','rejected','rejected','rejected']);assert.match(caption.textContent,/not yet verified.*advisory.*recheck integrity and capacity/);assert.match(caption.textContent,/do not represent simultaneous reservations/);
  group.children[2].events.click();assert.equal(scene.dataset.state,'settled');assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.match(caption.textContent,/128 local frames.*No automatic retry or eviction/);assert.equal(caption.attrs['aria-live'],'polite');assert.ok(panel.children.some(x=>x.textContent===c.limitations));assert.ok(panel.children.some(x=>x.href?.includes(c.measuredCommit+'/docs/performance.md')));assert.match(c.scope,/not a statistical benchmark or speedup claim/);
  for(const invalid of [{...c,ready:5},{...c,knownBytes:0},{...c,verifiedBytes:0},{...c,availableBytes:1},{...c,overBudget:true},{...c,finalReservedBytes:1},{...c,settlementMs:-1},{...c,preflightDenied:3},{...c,acceptedFrames:256},{...c,encodedBytes:0}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,cacheCapacity:invalid}}});await flush();assert.equal(getPanel(bad),undefined)}assert.match(evidenceCss,/@keyframes capacity-glow/);assert.match(evidenceCss,/\.pause-motion \.capacity-rack i::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.capacity-rack i::before/);assert.match(evidenceCss,/\.capacity-scene\{grid-template-columns:1fr\}/);assert.match(evidenceCss,/\.capacity-scene\[data-state="preflight"\] \.capacity-bar i\{width:0\}/);
});

test('capacity denial diagnostics show a subset of failure and do not invent unrestricted totals',async()=>{
  const getPanel=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle capacity-denial-story');const {ids}=simulate();await flush();const panel=getPanel(ids),c=snapshot.assetEvidence.capacityDenials;
  assert.ok(panel);assert.equal(c.measuredCommit,'bd3420541ca1e0fab8286b616f296040978ddcb3');assert.match(panel.children[0].textContent,/Historical/);assert.deepEqual([c.tests,c.assets,c.ready,c.failed,c.cacheCapacityDenied,c.coldDenials,c.warmDenials,c.acceptedFrames,c.encodedBytes,c.finalReservedBytes,c.settlementMs],[2,8,4,4,4,0,0,128,2101632,0,32.05]);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='denial-scene'),pool=scene.children[0],meter=scene.children[1],caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(scene.dataset.profile,'capped');assert.equal(pool.children[1].textContent,'4');assert.equal(meter.children[1].textContent,'4');assert.equal(pool.children[2].children.length,4);assert.match(meter.children[2].textContent,/not 4 additional failures/);assert.match(caption.textContent,/not queue backpressure/);
  for(const [i,key] of [[1,'cold'],[2,'warm']]){group.children[i].events.click();assert.equal(scene.dataset.profile,key);assert.equal(pool.children[1].textContent,'Not displayed');assert.equal(pool.children[2].children.length,0);assert.equal(meter.children[1].textContent,'0');assert.match(caption.textContent,/does not assert a total failure count or a performance improvement/);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1)}
  group.children[0].events.click();assert.equal(pool.children[2].children.length,4);assert.equal(caption.attrs['aria-live'],'polite');assert.ok(panel.children.some(x=>x.href?.endsWith(c.measuredCommit+'/docs/performance.md')));assert.match(c.scope,/not a comparative benchmark/);
  for(const invalid of [{...c,cacheCapacityDenied:5},{...c,failed:8},{...c,coldDenials:1},{...c,warmDenials:-1},{...c,encodedBytes:0},{...c,finalReservedBytes:1},{...c,settlementMs:-1}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,capacityDenials:invalid}}});await flush();assert.equal(getPanel(bad),undefined)}
  const {ids:historical}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,capacityDenials:{...c,measuredCommit:'a2198b2e287ab31c06ed6ae730fdd9177152e2b0'}}}});await flush();assert.match(getPanel(historical).children[0].textContent,/Historical/);
  assert.match(evidenceCss,/@keyframes denial-pulse/);assert.match(evidenceCss,/\.pause-motion \.denial-tile/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.denial-tile/);assert.match(evidenceCss,/\.denial-scene\{grid-template-columns:1fr\}/);
});

test('failed-slot re-arm concept depicts explicit bounded recovery without automatic I/O',async()=>{
  const getPanel=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle rearm-story');const {ids}=simulate();await flush();const p=getPanel(ids),r=snapshot.assetEvidence.failedSlotRearm;assert.ok(p);assert.match(p.children[0].textContent,/Historical/);assert.equal(r.measuredCommit,'d03c14d13b19f911106c22d1c8e9b63285f0cfde');assert.deepEqual([r.tests,r.assets,r.initialReady,r.initialFailed,r.rearmedSlots,r.maxBatchSlots,r.maxRearmsPerMembership,r.finalReady,r.physicalJobs,r.physicalFailures,r.acceptedFrames,r.finalReservedBytes,r.settlementMs],[3,2,1,1,1,16,1,2,3,1,64,0,6.838]);
  const group=p.children.find(x=>x.className==='capacity-controls'),scene=p.children.find(x=>x.className==='capacity-scene rearm-scene'),rack=scene.children[0],meter=scene.children[1],caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(rack.attrs['aria-hidden'],'true');assert.equal(caption.attrs['aria-live'],'polite');for(const [i,key,result,tile] of [[0,'failed','1 ready · 1 failed','rejected'],[1,'waiting','1 ready · 1 waiting','candidate'],[2,'settled','2 ready','verified']]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(meter.children[1].textContent,result);assert.deepEqual(rack.children.map(x=>x.dataset.result),['verified',tile]);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(i===1)assert.match(caption.textContent,/starts no I\/O or job/);if(i===2)assert.match(caption.textContent,/Three physical jobs included one failure/)}assert.ok(p.children.some(x=>x.href?.endsWith(r.measuredCommit+'/docs/performance.md')));assert.match(r.limitations,/No automatic retry, cache repair, remote control/);
  for(const invalid of [{...r,measuredCommit:'invalid'},{...r,rearmedSlots:2},{...r,maxBatchSlots:17},{...r,maxRearmsPerMembership:2},{...r,physicalFailures:0},{...r,acceptedFrames:0},{...r,finalReservedBytes:1},{...r,settlementMs:-1}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,failedSlotRearm:invalid}}});await flush();assert.equal(getPanel(bad),undefined)}
  const {ids:old}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,failedSlotRearm:{...r,measuredCommit:'bd3420541ca1e0fab8286b616f296040978ddcb3'}}}});await flush();assert.match(getPanel(old).children[0].textContent,/Historical/);assert.match(evidenceCss,/\.rearm-rack\{grid-template-columns:repeat\(2,minmax\(0,1fr\)\)/);assert.match(evidenceCss,/\.capacity-rack i\[data-result="verified"\]::before/);
});

test('entity-to-asset projection preserves selected versus omitted counts and distinguishes cold and warm observations',async()=>{
  const getPanel=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle projection-story');const {ids}=simulate();await flush();const p=getPanel(ids),r=snapshot.assetEvidence.entityAssetProjection;assert.ok(p);assert.match(p.children[0].textContent,/Historical/);assert.equal(r.measuredCommit,'c3d32bf96988d25eff217fdae9fe997185d1893a');assert.deepEqual([r.tests,r.viewRecords,r.ownPlayerRecords,r.remoteRecords,r.selected,r.omitted,r.readyPerView,r.views,r.retiredOnSwitch,r.stepsPerView,r.uniqueAssets,r.assetBytes,r.residentBytes,r.coldLocalLoads,r.warmCacheHits,r.totalPhysicalJobs,r.finalReservedBytes,r.coldSettlementMs,r.warmSettlementMs],[3,512,1,511,64,447,64,2,64,4,4,524288,2097152,4,4,8,0,38.740,15.074]);
  const group=p.children.find(x=>x.className==='capacity-controls'),scene=p.children.find(x=>x.className==='projection-scene'),view=scene.children[0],grid=view.children[1],info=scene.children[1],caption=p.children.find(x=>x.className==='capacity-caption');assert.equal(grid.attrs['aria-hidden'],'true');assert.equal(grid.children.length,64);assert.equal(info.children[3].children.length,4);assert.match(view.children[2].textContent,/64 selected \/ 511 remote · 447 omitted · own player excluded/);assert.equal(caption.attrs['aria-live'],'polite');for(const [i,key,result,label] of [[0,'select','64 selected','View A · projected'],[1,'cold','64 ready','View A · cold'],[2,'warm','64 ready','View B · warm']]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(info.children[1].textContent,result);assert.equal(view.children[0].textContent,label);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(i===0)assert.match(caption.textContent,/Sync itself performs no I\/O/);if(i===1)assert.match(info.children[2].textContent,/4 physical local loads · 4 explicit steps/);if(i===2)assert.match(caption.textContent,/all 64 prior memberships retired.*Four verified cache hits/)}assert.ok(p.children.find(x=>x.className==='proof-links').children.some(x=>x.href.endsWith(r.measuredCommit+'/docs/performance.md')));assert.match(r.limitations,/No native Rust view integration/);assert.match(r.scope,/not a statistical or comparative benchmark/);
  for(const invalid of [{...r,measuredCommit:'invalid'},{...r,viewRecords:513},{...r,selected:65},{...r,omitted:448},{...r,readyPerView:63},{...r,retiredOnSwitch:63},{...r,residentBytes:0},{...r,warmCacheHits:5},{...r,totalPhysicalJobs:9},{...r,finalReservedBytes:1},{...r,coldSettlementMs:-1}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,entityAssetProjection:invalid}}});await flush();assert.equal(getPanel(bad),undefined)}
  const {ids:old}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,entityAssetProjection:{...r,measuredCommit:'d03c14d13b19f911106c22d1c8e9b63285f0cfde'}}}});await flush();assert.match(getPanel(old).children[0].textContent,/Historical/);assert.match(evidenceCss,/@keyframes projection-sweep/);assert.match(evidenceCss,/\.pause-motion \.projection-grid::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.projection-grid::after/);assert.match(evidenceCss,/\.projection-scene\{grid-template-columns:1fr\}/);
});

test('local full-view interchange separates executed Node evidence from unexecuted native gate',async()=>{
  const getPanel=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle interchange-story');const {ids}=simulate();await flush();const panel=getPanel(ids),v=snapshot.assetEvidence.fullViewInterchange;assert.ok(panel);assert.match(panel.children[0].textContent,/Historical/);assert.equal(v.measuredCommit,'0bc179a4bd7c48b5c5b8a439e058cf793e238052');assert.match(v.protocolDocsBlob,/^[a-f0-9]{40}$/);assert.deepEqual([v.tests,v.views,v.viewRecords,v.encodedViewBytes,v.readyPerView,v.omittedPerView,v.uniqueAssets,v.assetBytes,v.coldLocalLoads,v.warmCacheHits,v.finalReservedBytes,v.coldSettlementMs,v.warmSettlementMs,v.nodeGolden,v.rustGolden],[3,2,512,12837,64,447,4,524288,4,4,0,32.107,14.871,'passed','unexecuted']);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='interchange-scene'),caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.deepEqual(scene.children.map(x=>x.children[1].textContent),['12,837 bytes','64 ready','Pending']);for(const [i,key] of [[0,'input'],[1,'projection'],[2,'gate']]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.deepEqual(scene.children.map(x=>x.dataset.active),['input','projection','gate'].map(x=>String(x===key)));if(i===0)assert.match(caption.textContent,/does not interpret deltas or grant ACK authority/);if(i===1)assert.match(caption.textContent,/64 ready memberships.*447 remote records.*four verified warm cache hits/);if(i===2)assert.match(caption.textContent,/Rust golden regression is unexecuted.*not a fresh native build/)}assert.match(v.scope,/not a percentile or comparative benchmark/);assert.match(v.limitations,/No new network transport/);assert.ok(panel.children.find(x=>x.className==='proof-links').children.some(x=>x.href.endsWith(v.measuredCommit+'/docs/protocol.md#local-presentation-only-full-view-interchange')));
  for(const invalid of [{...v,measuredCommit:'invalid'},{...v,protocolDocsBlob:'invalid'},{...v,viewRecords:513},{...v,encodedViewBytes:12838},{...v,readyPerView:63},{...v,omittedPerView:448},{...v,warmCacheHits:5},{...v,finalReservedBytes:1},{...v,coldSettlementMs:-1},{...v,nodeGolden:'unknown'},{...v,rustGolden:'passed'}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,fullViewInterchange:invalid}}});await flush();assert.equal(getPanel(bad),undefined)}
  const {ids:old}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,fullViewInterchange:{...v,measuredCommit:'c3d32bf96988d25eff217fdae9fe997185d1893a'}}}});await flush();assert.match(getPanel(old).children[0].textContent,/Historical/);assert.match(evidenceCss,/@keyframes interchange-glow/);assert.match(evidenceCss,/\.pause-motion \.interchange-stage::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.interchange-stage::before/);assert.match(evidenceCss,/\.interchange-scene\{grid-template-columns:1fr\}/);
});

test('native export gate separates authored code and expected refusals from positive native acceptance',async()=>{
  const getPanel=ids=>ids['#status'].children.find(x=>x.className==='benchmark asset-panel')?.children.find(x=>x.className==='signed-bundle native-export-story');const {ids}=simulate();await flush();const panel=getPanel(ids),n=snapshot.assetEvidence.nativeExportGate;assert.ok(panel);assert.match(panel.children[0].textContent,/Code present · positive native verification pending/);assert.equal(n.sourceCommit,snapshot.coreCommit);assert.match(n.clientDocsBlob,/^[a-f0-9]{40}$/);assert.equal(n.verificationDocsBlob,snapshot.coreCi.matrix.docsBlob);assert.deepEqual([n.nativeRegressionTests,n.strictIntegrationTests,n.nativeCiTargets,n.missingBinary,n.oldBinary,n.freshBuild,n.positiveIntegration,n.views,n.viewRecords,n.readyPerView,n.omittedPerView,n.coldLocalLoads,n.warmCacheHits,n.residentBytes,n.finalReservedBytes,n.coldSettlementMs,n.warmSettlementMs],[4,1,2,'rejected','rejected','unverified','unverified',2,512,64,447,4,4,2097152,0,41.060,13.988]);
  const group=panel.children.find(x=>x.className==='capacity-controls'),scene=panel.children.find(x=>x.className==='interchange-scene native-export-scene'),caption=panel.children.find(x=>x.className==='capacity-caption');assert.equal(caption.attrs['aria-live'],'polite');assert.deepEqual(scene.children.map(x=>x.children[1].textContent),['Code present','2 expected refusals','Unverified']);for(const [i,key] of [[0,'source'],[1,'refusal'],[2,'gate']]){group.children[i].events.click();assert.equal(scene.dataset.state,key);assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);assert.deepEqual(scene.children.map(x=>x.dataset.active),['source','refusal','gate'].map(x=>String(x===key)));if(i===0)assert.match(caption.textContent,/None of this is a successful fresh native build/);if(i===1)assert.match(caption.textContent,/negative observations do not verify positive integration/);if(i===2)assert.match(caption.textContent,/positive native result is unverified/)}assert.ok(panel.children.some(x=>x.className==='asset-job-evidence native-node-repeat'&&x.children[0].textContent.includes('not native')));assert.match(n.scope,/not native or comparative benchmarks/);assert.match(n.limitations,/No new native performance evidence/);assert.ok(panel.children.find(x=>x.className==='proof-links').children.some(x=>x.href.endsWith(n.sourceCommit+'/docs/verification.md')));
  for(const invalid of [{...n,sourceCommit:'0'.repeat(40)},{...n,clientDocsBlob:'invalid'},{...n,verificationDocsBlob:'0'.repeat(40)},{...n,nativeRegressionTests:5},{...n,missingBinary:'passed'},{...n,oldBinary:'passed'},{...n,freshBuild:'passed'},{...n,positiveIntegration:'passed'},{...n,readyPerView:65},{...n,finalReservedBytes:1},{...n,warmSettlementMs:-1}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,nativeExportGate:invalid}}});await flush();assert.equal(getPanel(bad),undefined)}assert.match(evidenceCss,/\.native-export-story:focus/);assert.match(evidenceCss,/\.native-export-story\{scroll-margin-top:150px/);
});

test('bounded local inspector timeline depicts four explicit observations and separate endpoint deltas',async()=>{
  const {ids}=simulate();await flush();const a=ids['#status'].children.find(x=>x.className==='benchmark asset-panel'),panel=a.children.find(x=>x.className==='signed-bundle resource-timeline-story');assert.ok(panel);const group=panel.children.find(x=>x.className==='resource-timeline-stops'),scene=panel.children.find(x=>x.className==='resource-timeline-view'),tiles=scene.children[0],readout=scene.children[1],caption=panel.children.find(x=>x.className==='resource-timeline-caption'),t=snapshot.assetEvidence.resourceTimeline;
  assert.equal(t.measuredCommit,'b0a6d6223e1205a04b816cf190fe22990732d618');assert.match(panel.children[0].textContent,/Historical/);assert.deepEqual([t.tests,t.schemaVersion,t.maxSamples,t.retained,t.dropped,t.firstSequence,t.lastSequence,t.slots,t.physicalLoads,t.deliveredBytes,t.encodedBytes,t.jsonBytesWithNewline,t.elapsedMs],[2,1,64,4,0,1,4,2,1,32768,32832,3734,10.794]);assert.equal(tiles.attrs['aria-hidden'],'true');assert.equal(tiles.children.length,2);assert.deepEqual(group.children.map(x=>x.dataset.timelinePhase),['idle','pending','ready','closed']);
  for(const [i,key,result] of [[0,'idle','No desired references'],[1,'pending','2 references pending'],[2,'ready','2 references verified'],[3,'closed','View released']]){group.children[i].events.click();assert.equal(scene.dataset.scenario,key);assert.equal(readout.children[1].textContent,result);assert.equal(readout.children[2].textContent,'Recorded observation '+(i+1)+' of 4');assert.equal(group.children.filter(x=>x.attrs['aria-pressed']==='true').length,1);if(key==='pending')assert.match(caption.textContent,/not content verification/);if(key==='closed')assert.match(caption.textContent,/not current residency/);}
  assert.equal(caption.attrs['aria-live'],'polite');assert.ok(panel.children.some(x=>x.textContent===t.limitations));assert.ok(panel.children.some(x=>x.href?.includes(t.measuredCommit+'/docs/asset-streaming.md')));assert.match(t.limitations,/retained endpoints only/);
  for(const invalid of [{...t,measuredCommit:'invalid'},{...t,maxSamples:65},{...t,retained:64},{...t,dropped:1},{...t,lastSequence:5},{...t,physicalLoads:2},{...t,encodedBytes:32768},{...t,elapsedMs:-1},{...t,phases:['idle','ready','closed','pending']}]){const {ids:bad}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,resourceTimeline:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='signed-bundle resource-timeline-story'));}
  assert.match(evidenceCss,/@keyframes resource-timeline-pulse/);assert.match(evidenceCss,/\.pause-motion \.resource-timeline-tiles i::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.resource-timeline-tiles i::before/);assert.match(evidenceCss,/max-width:760px\)\{\.resource-timeline-stops\{grid-template-columns:repeat\(2,minmax\(0,1fr\)\)/);
});

test('asset fixture evidence renders exact bounded facts and rejects stale revisions',async()=>{
  const {ids}=simulate();await flush();const a=snapshot.assetEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark asset-panel');assert.ok(panel);
  assert.equal(a.chunkBytes,16384);assert.equal(a.catalogMaxBytes,16777216);assert.equal(a.profileAssets,8);assert.equal(a.profileBytes,4194304);assert.equal(a.warmHits,24);assert.equal(a.warmPasses,3);
  assert.deepEqual({profileAssets:a.audit.profileAssets,verifiedAssets:a.audit.verifiedAssets,verifiedBytes:a.audit.verifiedBytes,missingAssets:a.audit.missingAssets,unusableAssets:a.audit.unusableAssets,elapsedMs:a.audit.elapsedMs},{profileAssets:8,verifiedAssets:8,verifiedBytes:4194304,missingAssets:0,unusableAssets:0,elapsedMs:24.355});
  assert.deepEqual({algorithm:a.signature.algorithm,format:a.signature.format,canonicalBytes:a.signature.canonicalBytes,profileAssets:a.signature.profileAssets,verificationSamples:a.signature.verificationSamples,p99Ms:a.signature.p99Ms},{algorithm:'Ed25519',format:'FLARE-ASSET-CATALOG/1',canonicalBytes:714,profileAssets:8,verificationSamples:100,p99Ms:.532});
  const stages=panel.children.find(x=>x.className==='asset-evidence-grid');assert.deepEqual(stages.children.map(x=>x.children[1].textContent),a.stages);assert.ok(panel.children.some(x=>x.textContent===a.limitations));const links=panel.children.find(x=>x.className==='proof-links').children;assert.ok(links.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/asset-streaming.md')));assert.ok(links.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/performance.md')));
  const data={...snapshot,assetEvidence:{...snapshot.assetEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark asset-panel'));
});

test('signed catalog visualization keeps trust and activation gates separate',()=>{
  assert.match(html,/Signed catalog/);assert.match(html,/EXACT ID \+ REVISION PIN/);assert.match(html,/CONTENT REHASH STILL REQUIRED/);
  assert.match(script,/separately trusted key/);assert.match(script,/grants no execution or update authority/);
  assert.match(css,/\.asset-stage\[data-stage="signature"\] \.asset-signature-result/);assert.match(css,/@keyframes asset-sign/);
});

test('bounded asset queue illustrates waiting cancellation, active settlement and drain separately',async()=>{
  const {ids,jobStates}=simulate();await flush();
  jobStates[1].events.click();assert.equal(ids['#job-stage'].dataset.state,'queued');assert.equal(ids['#job-reserved'].textContent,'3.5 MiB / 8 MiB');assert.match(ids['#job-caption'].textContent,/immediately/);assert.equal(jobStates[1].attrs['aria-pressed'],'true');
  jobStates[2].events.click();assert.equal(ids['#job-reserved'].textContent,'4 MiB / 8 MiB');assert.match(ids['#job-caption'].textContent,/until cleanup settles/);assert.equal(jobStates[1].attrs['aria-pressed'],'false');
  jobStates[3].events.click();assert.match(ids['#job-count'].textContent,/0 active · 0 queued/);assert.match(ids['#job-caption'].textContent,/no guaranteed deadline/);assert.match(ids['#job-result'].textContent,/CLOSED · DRAINED/);
  jobStates[0].events.click();assert.match(ids['#job-count'].textContent,/1 active · 7 queued/);
  assert.match(html,/Asset job queue concept/);assert.match(css,/@keyframes job-scan/);assert.match(css,/\.pause-motion \.job-stage \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.job-stage \*/);
  const j=snapshot.assetEvidence.jobs;assert.deepEqual([j.tests,j.maxActive,j.maxOutstanding,j.maxReservedBytes,j.batchJobs,j.batchQueued,j.batchReservedBytes,j.coldCompleted,j.warmCompleted,j.finalActive,j.finalQueued,j.finalReservedBytes],[4,1,16,8388608,8,7,4194304,8,8,0,0,0]);
  const panel=ids['#status'].children.find(x=>x.className==='benchmark asset-panel');const block=panel.children.find(x=>x.className==='asset-job-evidence');assert.ok(block);assert.match(block.children[2].textContent,/8 cold \/ 8 warm completions/);
  const data={...snapshot,assetEvidence:{...snapshot.assetEvidence,jobs:{...j,batchReservedBytes:j.maxReservedBytes+1}}};const {ids:invalid}=simulate({data});await flush();assert.ok(!invalid['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='asset-job-evidence'));
});

test('shared content demand distinguishes single cancellation, last consumer drain and release',async()=>{
  const {ids,demandStates}=simulate();await flush();
  demandStates[1].events.click();assert.equal(ids['#demand-stage'].dataset.state,'one');assert.equal(ids['#demand-count'].textContent,'3 pending consumers');assert.match(ids['#demand-caption'].textContent,/only that request/);assert.equal(demandStates[1].attrs['aria-pressed'],'true');
  demandStates[2].events.click();assert.equal(ids['#demand-group'].textContent,'CANCELLATION REQUESTED');assert.match(ids['#demand-caption'].textContent,/cannot accept new consumers until settlement/);assert.equal(demandStates[1].attrs['aria-pressed'],'false');
  demandStates[3].events.click();assert.equal(ids['#demand-result'].textContent,'DRAIN COMPLETE');assert.match(ids['#demand-caption'].textContent,/membership check/);
  demandStates[0].events.click();assert.equal(ids['#demand-count'].textContent,'4 pending consumers');assert.match(ids['#demand-caption'].textContent,/independent verified copy/);
  assert.match(html,/Shared asset demand concept/);assert.match(css,/@keyframes demand-flow/);assert.match(css,/\.pause-motion \.demand-stage \*::after/);
  const d=snapshot.assetEvidence.demand;assert.deepEqual([d.tests,d.maxConsumers,d.maxGroups,d.maxDeliveryBytes,d.batchConsumers,d.batchGroups,d.batchDeliveryBytes,d.batchJobBytes,d.coldCompleted,d.warmCompleted,d.finalConsumers,d.finalGroups,d.finalReservedBytes],[5,64,16,8388608,16,4,8388608,2097152,16,16,0,0,0]);
  const panel=ids['#status'].children.find(x=>x.className==='benchmark asset-panel');const block=panel.children.find(x=>x.className==='asset-job-evidence demand-evidence');assert.ok(block);assert.match(block.children[2].textContent,/8 MiB expected delivery copies · 2 MiB expected job content/);
  const data={...snapshot,assetEvidence:{...snapshot.assetEvidence,demand:{...d,batchJobBytes:1}}};const {ids:invalid}=simulate({data});await flush();assert.ok(!invalid['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='asset-job-evidence demand-evidence'));
});

test('presentation residency shares verified contents and releases only the last reference',async()=>{
  const {ids,residencyStates}=simulate();await flush();
  residencyStates[1].events.click();assert.equal(ids['#residency-count'].textContent,'32 / 64');assert.equal(ids['#residency-bytes'].textContent,'2 MiB / 8 MiB');assert.match(ids['#residency-caption'].textContent,/without disk access/);assert.equal(residencyStates[1].attrs['aria-pressed'],'true');
  residencyStates[2].events.click();assert.equal(ids['#residency-count'].textContent,'16 / 64');assert.equal(ids['#residency-bytes'].textContent,'2 MiB / 8 MiB');assert.equal(residencyStates[1].attrs['aria-pressed'],'false');
  residencyStates[3].events.click();assert.equal(ids['#residency-bytes'].textContent,'0 MiB / 8 MiB');assert.match(ids['#residency-caption'].textContent,/Disk cache data is not deleted/);
  residencyStates[0].events.click();assert.equal(ids['#residency-stage'].dataset.state,'initial');assert.match(html,/Presentation residency concept/);assert.match(css,/@keyframes residency-glow/);assert.match(css,/\.pause-motion \.residency-stage \*/);
  const r=snapshot.assetEvidence.residency;assert.deepEqual([r.tests,r.maxSlots,r.maxUniqueBytes,r.initialSlots,r.additionalSlots,r.readySlots,r.uniqueContents,r.retainedBytes,r.afterPartialReleaseBytes,r.finalBytes],[4,64,8388608,16,16,32,4,2097152,2097152,0]);
  const panel=ids['#status'].children.find(x=>x.className==='benchmark asset-panel');const block=panel.children.find(x=>x.className==='asset-job-evidence residency-evidence');assert.ok(block);assert.match(block.children[1].textContent,/32 ready synthetic slots · 4 unique contents · 2 MiB retained logical payload/);
  for(const residency of [{...r,retainedBytes:1},{...r,finalBytes:1},{...r,readySlots:65}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,residency}}});await flush();assert.ok(!invalid['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='asset-job-evidence residency-evidence'));}
});

test('desired visibility slides through four complete views and final release',async()=>{
  const {ids,visibilityStates}=simulate();await flush();
  for(let i=0;i<4;i++){visibilityStates[i].events.click();assert.equal(ids['#visibility-revision'].textContent,'VIEW '+(i+1)+' / 4');assert.equal(ids['#visibility-count'].textContent,'32 / 64');assert.equal(visibilityStates[i].attrs['aria-pressed'],'true');assert.equal(visibilityStates.filter(b=>b.attrs['aria-pressed']==='true').length,1);}
  visibilityStates[1].events.click();assert.match(ids['#visibility-caption'].textContent,/retains 16 previous slots, retires 16 and adds 16/);visibilityStates[2].events.click();assert.match(ids['#visibility-caption'].textContent,/capacity pressure defers work/);
  visibilityStates[4].events.click();assert.equal(ids['#visibility-stage'].dataset.state,'empty');assert.equal(ids['#visibility-count'].textContent,'0 / 64');assert.match(ids['#visibility-caption'].textContent,/zero reservations/);
  assert.match(html,/Desired resource visibility concept/);assert.match(css,/@keyframes visibility-scan/);assert.match(css,/\.pause-motion \.visibility-stage \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.visibility-stage \*/);
  const v=snapshot.assetEvidence.visibility;assert.deepEqual([v.tests,v.maxSlots,v.maxStepStarts,v.views,v.slotsPerView,v.retainedPerTransition,v.starts,v.retirements,v.steps,v.profileStepMax,v.uniqueAssets,v.peakLogicalBytes,v.finalReservedBytes],[5,64,16,4,32,16,80,80,10,8,8,4194304,0]);
  const block=ids['#status'].children.find(x=>x.className==='benchmark asset-panel').children.find(x=>x.className==='asset-job-evidence visibility-evidence');assert.ok(block);assert.match(block.children[2].textContent,/80 starts \/ 80 retirements · 10 explicit steps · maximum 8 starts/);
  for(const visibility of [{...v,starts:79},{...v,retirements:79},{...v,profileStepMax:17},{...v,finalReservedBytes:1}]){const {ids:invalid}=simulate({data:{...snapshot,assetEvidence:{...snapshot.assetEvidence,visibility}}});await flush();assert.ok(!invalid['#status'].children.find(x=>x.className==='benchmark asset-panel').children.some(x=>x.className==='asset-job-evidence visibility-evidence'));}
});

test('cooperative asset cancellation separates pre-commit cleanup from retained verified content',async()=>{
  const {ids,assetStages}=simulate();await flush();
  assetStages[5].events.click();assert.equal(ids['#asset-stage'].dataset.stage,'cancel-before');assert.equal(assetStages[5].attrs['aria-pressed'],'true');assert.match(ids['#asset-caption'].textContent,/releases its reservation and slot/);assert.match(ids['#asset-caption'].textContent,/Nothing new is published/);
  assetStages[6].events.click();assert.equal(ids['#asset-stage'].dataset.stage,'cancel-after');assert.equal(assetStages[5].attrs['aria-pressed'],'false');assert.equal(assetStages[6].attrs['aria-pressed'],'true');assert.match(ids['#asset-caption'].textContent,/shared verified content is retained/);assert.match(ids['#asset-caption'].textContent,/not delivered/);
  assert.match(html,/PUBLICATION STOPPED/);assert.match(html,/DELIVERY SUPPRESSED/);assert.match(html,/VERIFIED SHARED CACHE RETAINED/);
  assert.match(css,/\.pause-motion \.asset-stage\[data-stage="cancel-before"\]/);assert.match(css,/@keyframes asset-retained/);
  const a=snapshot.assetEvidence,c=a.cancellation;assert.equal(c.tests,4);assert.match(c.limitations,/no OS I\/O interruption/);const panel=ids['#status'].children.find(x=>x.className==='benchmark asset-panel');const block=panel.children.find(x=>x.className==='asset-cancel-evidence');assert.equal(block.children[0].textContent,'4 local cancellation tests');assert.equal(block.children[2].textContent,c.afterCommit);
  const data={...snapshot,assetEvidence:{...a,cancellation:{...c,tests:0}}};const {ids:invalid}=simulate({data});await flush();assert.ok(!invalid['#status'].children.some(x=>x.className==='benchmark asset-panel'));
});

test('resource inspector concept separates the local precursor from the planned profiler',()=>{
  const source=script.slice(script.indexOf('// Browser-local Studio illustration'),script.indexOf('const dimensionButtons='));
  const root={dataset:{inspectorView:'local'}},caption={};
  const button=key=>({dataset:{inspector:key},attrs:{},setAttribute(k,v){this.attrs[k]=v},addEventListener(k,fn){this[k]=fn}});
  const buttons=['local','future','invalid'].map(button),ids={'#inspector-concept':root,'#inspector-caption':caption};
  runInNewContext(source,{document:{querySelector:s=>ids[s],querySelectorAll:()=>buttons}});
  buttons[1].click();assert.equal(root.dataset.inspectorView,'future');assert.equal(buttons[1].attrs['aria-pressed'],'true');assert.match(caption.textContent,/not implemented/);
  buttons[2].click();assert.equal(root.dataset.inspectorView,'future');
  assert.match(html,/RESOURCE PULSE/);assert.match(html,/NOT LIVE TELEMETRY/);assert.match(html,/No history, remote administration or live CPU\/RAM\/network profiler/);
  assert.match(css,/@keyframes inspector-pulse/);assert.match(css,/\.pause-motion \.inspector-scan i/);
});

test('resource inspector evidence renders exact local samples and rejects stale data',async()=>{
  const {ids}=simulate();await flush();const evidence=snapshot.resourceInspectorEvidence;
  if(evidence){const panel=ids['#status'].children.find(x=>x.className==='benchmark inspector-panel');assert.ok(panel);const cards=panel.children.find(x=>x.className==='inspector-evidence-grid');assert.equal(cards.children.length,evidence.resources.length);assert.ok(panel.children.some(x=>x.textContent===evidence.limitations));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/performance.md')));assert.ok(evidence.profiles.some(x=>x.maxMs>33.333));}
  const data={...snapshot,resourceInspectorEvidence:{...snapshot.resourceInspectorEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark inspector-panel'));
});

test('replay timeline stays a bounded original concept instead of live tooling',()=>{
  assert.match(html,/class="replay-story"/);assert.match(html,/Local deterministic replay precursor/);assert.match(html,/120 TICKS MAX/);assert.match(html,/NONE IN DOCUMENTED BASELINE/);assert.match(html,/No live capture, packet injection, external replay import, persistent file, personal data, game footage or timeline debugger/);
  assert.match(css,/@keyframes replay-scan/);assert.match(css,/\.pause-motion \.replay-cursor/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.replay-cursor/);
});

test('replay delivery concept exposes documented outage and resync without claiming a network',async()=>{
  const {ids,replayModes}=simulate();await flush();replayModes[1].events.click();assert.equal(ids['#replay-stage'].dataset.mode,'outage');assert.equal(replayModes[1].attrs['aria-pressed'],'true');assert.equal(replayModes[0].attrs['aria-pressed'],'false');assert.match(ids['#replay-caption'].textContent,/6 snapshots are omitted, 34 other ACKs are withheld/);assert.equal(ids['#replay-result-text'].textContent,'NONE IN OUTAGE REPLAY');assert.equal(ids['#replay-result-detail'].textContent,'VIEW RECOVERED · FULL RESYNC');assert.match(css,/\.replay-stage\[data-mode="outage"\] \.replay-outage-note/);
});

test('replay evidence renders exact bounded samples and rejects stale revisions',async()=>{
  const {ids}=simulate();await flush();const r=snapshot.replayEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark replay-panel');assert.ok(panel);const cards=panel.children.find(x=>x.className==='replay-evidence-grid');assert.equal(cards.children.length,r.layouts.length);assert.deepEqual([r.omittedSnapshots,r.withheldAcks,r.resyncs,r.resyncTick,r.finalViewTick],[6,34,1,90,119]);const delivery=panel.children.find(x=>x.className==='replay-delivery-grid');assert.deepEqual(delivery.children.map(x=>x.children[0].textContent),['6 / 120',34,'Tick 90']);assert.ok(panel.children.some(x=>x.textContent===r.outcome));assert.ok(panel.children.some(x=>x.textContent===r.limitations));const links=panel.children.find(x=>x.className==='proof-links').children;assert.ok(links.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/replay.md')));
  const data={...snapshot,replayEvidence:{...snapshot.replayEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark replay-panel'));
});

test('client diagnostic concept separates headless reports from the planned overlay',async()=>{
  const {ids,diagnostics}=simulate();await flush();diagnostics[1].events.click();assert.equal(ids['#diagnostics-concept'].dataset.view,'future');assert.equal(diagnostics[1].attrs['aria-pressed'],'true');assert.equal(diagnostics[0].attrs['aria-pressed'],'false');assert.match(ids['#diagnostics-caption'].textContent,/not implemented/);diagnostics[0].events.click();assert.match(ids['#diagnostics-caption'].textContent,/terminal report/);
  assert.match(html,/Local headless diagnostic precursor/);assert.match(html,/SCHEMA 1/);assert.match(html,/GRAPHICAL CLIENT OVERLAY/);assert.match(html,/ORIGINAL CONCEPT · NOT GAMEPLAY · NOT CLIENT UI/);assert.match(html,/not real FPS, RTT, wire traffic or gameplay/);
  assert.match(css,/@keyframes diagnostics-bar/);assert.match(css,/diagnostics-concept\[data-view="future"\] \.diagnostics-future/);assert.match(css,/\.pause-motion \.diagnostics-concept \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.diagnostics-concept \*/);
});

test('diagnostic evidence renders exact local scope and rejects stale revisions',async()=>{
  const {ids}=simulate();await flush();const d=snapshot.diagnosticsEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark diagnostics-panel');assert.ok(panel);assert.equal(d.windowSamples,120);assert.equal(d.schemaVersion,1);const sample=panel.children.find(x=>x.className==='diagnostics-sample-grid');assert.deepEqual(sample.children.map(x=>Number(x.children[0].textContent)),[d.fixtureSample.appliedSnapshots,d.fixtureSample.blendedCorrections,d.fixtureSample.visiblePlaceholders]);assert.ok(panel.children.some(x=>x.textContent===d.limitations));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/client-presentation.md')));
  const data={...snapshot,diagnosticsEvidence:{...snapshot.diagnosticsEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark diagnostics-panel'));
});

test('entity inspector concept filters only the documented accepted local view',async()=>{
  const {ids,entityFilters}=simulate();await flush();entityFilters[1].events.click();assert.equal(ids['#entity-console'].dataset.filter,'players');assert.equal(entityFilters[1].attrs['aria-pressed'],'true');assert.match(ids['#entity-caption'].textContent,/single synthetic remote-player row/);entityFilters[2].events.click();assert.equal(ids['#entity-console'].dataset.filter,'objects');assert.match(ids['#entity-caption'].textContent,/no matching remote-object row/);
  assert.match(html,/See what the client/);assert.match(html,/LOCAL VIEW · TICK 4/);assert.match(html,/MAX 64 ROWS \/ PAGE/);assert.match(html,/VIEW CAP 512/);assert.match(html,/NO REMOTE QUERY · NO WRITES · NO HISTORY/);
  assert.match(css,/@keyframes entity-scan/);assert.match(css,/entity-console\[data-filter="objects"\] \.entity-empty/);assert.match(css,/\.pause-motion \.entity-console \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.entity-console \*/);
});

test('entity inspector evidence is revision-pinned, bounded and rejects stale data',async()=>{
  const {ids}=simulate();await flush();const i=snapshot.entityInspectorEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark entity-inspector-panel');assert.ok(panel);assert.equal(i.viewCap,512);assert.equal(i.pageCap,64);assert.equal(i.tests,4);assert.equal(i.fixtureRemoteRows,1);assert.ok(panel.children.some(x=>x.textContent===i.limitations));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/client-presentation.md')));
  const data={...snapshot,entityInspectorEvidence:{...snapshot.entityInspectorEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark entity-inspector-panel'));
});

test('local reconnect concept moves through fail-closed suspension and fresh resume',async()=>{
  const {ids,reconnects}=simulate();await flush();reconnects[1].events.click();assert.equal(ids['#reconnect-stage'].dataset.state,'suspended');assert.equal(reconnects[1].attrs['aria-pressed'],'true');assert.equal(reconnects[0].attrs['aria-pressed'],'false');assert.match(ids['#reconnect-caption'].textContent,/cannot submit movement or receive replicas/);reconnects[2].events.click();assert.equal(ids['#reconnect-stage'].dataset.state,'resumed');assert.match(ids['#reconnect-caption'].textContent,/fresh endpoint begins with a full snapshot/);
  assert.match(html,/Lose the signal/);assert.match(html,/OPTIONAL LOCAL GRACE/);assert.match(html,/≤ 300 TICKS/);assert.match(html,/NOT AN AUTH TOKEN/);assert.match(html,/ORIGINAL CONCEPT · TRUSTED IN-PROCESS FIXTURE · NO LIVE NETWORK/);
  assert.match(css,/@keyframes reconnect-packet/);assert.match(css,/reconnect-stage\[data-state="suspended"\] \.reconnect-hold/);assert.match(css,/reconnect-stage\[data-state="resumed"\] \.reconnect-fresh/);assert.match(css,/\.pause-motion \.reconnect-stage \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.reconnect-stage \*/);
});

test('reconnect evidence is revision-pinned, bounded and rejects stale data',async()=>{
  const {ids}=simulate();await flush();const r=snapshot.reconnectEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark reconnect-panel');assert.ok(panel);assert.equal(r.maxGraceTicks,300);assert.equal(r.states.length,3);assert.match(r.securityBlob,/^[a-f0-9]{40}$/);const states=panel.children.find(x=>x.className==='reconnect-evidence-grid');assert.deepEqual(states.children.map(x=>x.children[1].textContent),r.states);const links=panel.children.find(x=>x.className==='proof-links').children;assert.ok(links.some(x=>x.href?.endsWith(snapshot.coreCommit+'/SECURITY.md')));assert.ok(links.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/client-presentation.md')));assert.ok(panel.children.some(x=>x.textContent===r.limitations));
  const data={...snapshot,reconnectEvidence:{...snapshot.reconnectEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark reconnect-panel'));
});

test('authority boundary separates bounded intent from rejected client claims',async()=>{
  const {ids,authorities}=simulate();await flush();authorities[1].events.click();assert.equal(ids['#authority-stage'].dataset.authority,'claim');assert.equal(authorities[1].attrs['aria-pressed'],'true');assert.equal(authorities[0].attrs['aria-pressed'],'false');assert.match(ids['#authority-caption'].textContent,/Rejected by design/);authorities[0].events.click();assert.match(ids['#authority-caption'].textContent,/bounded sequenced movement intent/);
  assert.match(html,/Trust the world/);assert.match(html,/Client claims about position, ownership, money, inventory or dimensions are never authority/);assert.match(html,/REJECTED/);assert.match(html,/BEFORE WORLD MUTATION/);assert.match(html,/NO LIVE NETWORK/);
  assert.match(css,/@keyframes authority-packet/);assert.match(css,/authority-stage\[data-authority="claim"\] \.authority-reject/);assert.match(css,/\.pause-motion \.authority-stage \*/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.authority-stage \*/);
});

test('security evidence is revision-pinned and rejects stale boundary data',async()=>{
  const {ids}=simulate();await flush();const s=snapshot.securityEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark security-panel');assert.ok(panel);assert.match(s.securityBlob,/^[a-f0-9]{40}$/);assert.equal(s.rejectedClaims.length,5);const grid=panel.children.find(x=>x.className==='security-evidence-grid');assert.deepEqual(grid.children.map(x=>x.children[1].textContent),s.rejectedClaims);assert.ok(panel.children.some(x=>x.textContent?.includes('Still pending:')));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/SECURITY.md')));
  const data={...snapshot,securityEvidence:{...snapshot.securityEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark security-panel'));
});

test('creator section distinguishes all three planned package targets from available fixtures',()=>{
  assert.match(html,/id="creator-platform-title"/);
  assert.match(html,/<h4>Gamemodes<\/h4>/);
  assert.match(html,/<h4>Server plugins<\/h4>/);
  assert.match(html,/<h4>Client plugins<\/h4>/);
  assert.match(html,/TypeScript first/);
  assert.match(html,/No public SDK or third-party runtime is available yet/);
  assert.match(css,/creator-targets/);
});

test('creator language map distinguishes local authoring, planned runtime and optional candidates',()=>{
  const map=html.split('<section class="language-map"')[1]?.split('</section>')[0];assert.ok(map);assert.match(map,/aria-labelledby="language-map-title"/);assert.match(map,/Reviewed roadmap at 8fc5be6/);assert.match(map,/8fc5be60dd901aa4f55b07c5d6ee8bb2f43695c6\/ROADMAP.md/);
  const rows=[...map.matchAll(/<li data-language="([^"]+)">([\s\S]*?)<\/li>/g)];assert.deepEqual(rows.map(x=>x[1]),['typescript','javascript','web','rust','other']);assert.match(rows[0][2],/Local data authoring only[\s\S]*Public runtime planned[\s\S]*not executable mods/);assert.match(rows[1][2],/Compatibility planned[\s\S]*not supported today/);assert.match(rows[2][2],/Client UI planned[\s\S]*cannot change authoritative game state/);assert.match(rows[3][2],/Core implementation[\s\S]*arbitrary native plugins are not supported/);assert.match(rows[4][2],/Optional future candidates[\s\S]*Neither language is currently supported/);assert.ok(rows.every(x=>x[2].includes('aria-hidden="true"')));assert.match(map,/No public creator SDK, third-party script execution or game interface is available/);
  assert.match(snapshot.milestones.find(x=>x.id==='M09').detail,/JavaScript-compatible authoring and client HTML\/CSS UI planned[\s\S]*C# and Lua optional later candidates, not supported today/);assert.match(technologyCss,/\.language-map-list>li\{grid-template-columns:46px minmax\(0,1fr\)/);assert.match(technologyCss,/max-width:420px[\s\S]*\.language-map-list p\{grid-column:1\/-1\}/);
});

test('release gates remain disabled placeholders without fictional downloads or server data',()=>{
  assert.match(html,/class="release-gates"/);assert.match(html,/AWAITING VERIFICATION/);assert.match(html,/NO ARTIFACT PUBLISHED/);assert.match(html,/REGISTRY PLANNED/);assert.match(html,/NO LIVE DATA/);assert.match(html,/no installer, launcher or production server package today/i);assert.match(html,/No listings, locations, ping values or player counts are connected yet/);
  assert.equal((html.match(/class="release-disabled" disabled/g)||[]).length,2);assert.match(html,/Original browser-local concepts · no game integration · no live service · no public deployment/);
  assert.match(css,/@keyframes release-orbit/);assert.match(css,/@keyframes radar-sweep/);assert.match(css,/\.pause-motion \.release-orbits/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.release-orbits/);
});

test('release readiness reports observation only, never enables disabled download or discovery controls',async()=>{
  const {ids}=simulate();await flush();const cards=ids['#release-evidence'].children;assert.equal(cards.length,3);assert.deepEqual(cards.map(x=>x.children[1].textContent),['0 / 4 jobs successful','0 listed / 6 expected','Planned · M11']);assert.deepEqual(cards.map(x=>x.dataset.result),['blocked','blocked','planned']);assert.equal(cards[0].children[3].href,'https://github.com/Xivonaut/flaremp/actions/runs/'+snapshot.coreCi.runId);assert.match(cards[1].children[2].textContent,/not a verified release or public download/);assert.ok(cards[2].children[3].href.endsWith(snapshot.coreCommit+'/ROADMAP.md'));
  const stale={...snapshot,coreCi:{...snapshot.coreCi,matrix:{...snapshot.coreCi.matrix,sourceCommit:'95a9c347e3ddda2887e25ea2c0970b93b632704e'}}};const {ids:bad}=simulate({data:stale});await flush();assert.deepEqual(bad['#release-evidence'].children.map(x=>x.children[1].textContent),['Not confirmed','Not confirmed','Planned · M11']);const green={...snapshot,coreCi:{...snapshot.coreCi,conclusion:'success',matrix:{...snapshot.coreCi.matrix,artifactsListed:6,jobs:snapshot.coreCi.matrix.jobs.map(x=>({...x,conclusion:'success'}))}}};const {ids:ok}=simulate({data:green});await flush();assert.deepEqual(ok['#release-evidence'].children.map(x=>x.children[1].textContent),['4 / 4 jobs successful','6 listed / 6 expected','Planned · M11']);assert.match(ok['#release-evidence'].children[1].children[2].textContent,/distribution approval are separate/);assert.equal((html.match(/class="release-disabled" disabled/g)||[]).length,2);assert.match(html,/Even a green CI run or a private test artifact does not unlock public downloads/);assert.match(html,/id="release-evidence" aria-live="polite"/);assert.match(technologyCss,/\.release-evidence-grid\{grid-template-columns:1fr\}/);
});

test('Access preview exposes planned platform controls without a live query or release',()=>{
  assert.match(html,/<a href="#access">Access<\/a>/);assert.match(html,/<section class="release-gates" id="access" tabindex="-1"/);
  const packages=html.split('<div class="access-console" aria-label="Planned download targets">')[1]?.split('<button type="button" class="release-disabled"')[0];assert.ok(packages);assert.equal((packages.match(/class="access-package-state">NOT AVAILABLE</g)||[]).length,2);assert.match(packages,/Windows client/);assert.match(packages,/Linux server/);assert.match(packages,/No release version, checksum, package size or file link is available/);assert.doesNotMatch(packages,/<a\b|\bdownload=/);
  const preview=html.split('<section class="access-console discovery-console"')[1]?.split('</section>')[0];assert.ok(preview);assert.match(preview,/CONCEPT ONLY/);assert.match(preview,/No registry or query is connected/);assert.match(preview,/<input type="search" disabled/);assert.equal((preview.match(/<select disabled>/g)||[]).length,2);assert.equal((preview.match(/<th scope="col">/g)||[]).length,4);assert.match(preview,/<tbody><tr><td colspan="4">[\s\S]*?No listings available[\s\S]*?<\/td><\/tr><\/tbody>/);assert.doesNotMatch(preview,/<form\b|\baction=|\bname=|\bvalue=|<a\b/);
  assert.match(technologyCss,/\.discovery-filters input,\.discovery-filters select\{[^}]*min-height:44px/);assert.match(technologyCss,/\.discovery-table\{[^}]*table-layout:fixed/);assert.match(technologyCss,/max-width:420px\)\{#access[\s\S]*?\.discovery-filters\{grid-template-columns:1fr\}/);
  assert.equal(snapshot.milestones.find(x=>x.id==='M11').status,'planned');assert.match(snapshot.milestones.find(x=>x.id==='M11').detail,/inactive concept placeholders/);
});

test('hero camera follows native scroll, coalesces frames, clamps and resets on motion pause',()=>{
  const code=script.slice(script.indexOf('// Natural-scroll'),script.indexOf('const dimension='));
  let top=0,paused=false;const frames=[],events={},vars={};const stage={offsetHeight:1600,getBoundingClientRect:()=>({top})},hero={offsetHeight:800,style:{setProperty:(k,v)=>vars[k]=Number(v)}};
  const event=(k,fn)=>events[k]=fn,media={matches:false,addEventListener:event},motion={addEventListener:event},motionSecondary={addEventListener:(k,fn)=>events['mobile-'+k]=fn};const window={requestAnimationFrame:fn=>frames.push(fn),addEventListener:event};
  runInNewContext(code,{window,reduceMotion:media,motion,motionControls:[motion,motionSecondary],document:{querySelector:s=>s==='#hero-stage'?stage:hero,documentElement:{classList:{contains:()=>paused}}}});
  frames.shift()();assert.equal(vars['--camera-zoom'],1);
  top=-400;events.scroll();events.scroll();assert.equal(frames.length,1);frames.shift()();assert.equal(vars['--camera-zoom'],1.24);assert.ok(vars['--title-alpha']<1);
  top=-3000;events.scroll();frames.shift()();assert.equal(vars['--camera-zoom'],1.48);assert.equal(vars['--chapter-alpha'],1);
  paused=true;events.click();frames.shift()();assert.equal(vars['--camera-zoom'],1);assert.equal(vars['--title-alpha'],1);
  paused=false;events['mobile-click']();frames.shift()();assert.equal(vars['--camera-zoom'],1.48);paused=true;events['mobile-click']();frames.shift()();assert.equal(vars['--camera-zoom'],1);
  paused=false;media.matches=true;events.change();frames.shift()();assert.equal(vars['--camera-progress'],0);
  assert.match(css,/\.hero-foreground/);assert.match(css,/\.hero-stage.*position:sticky/);assert.match(css,/prefers-reduced-motion:reduce/);
});

test('cinematic chapter transitions progressively enhance native scroll and honor motion controls',()=>{
  assert.match(html,/chapter-portal chapter-network/);assert.match(html,/chapter-portal chapter-build/);
  assert.match(css,/@supports\(animation-timeline:view\(\)\)/);
  assert.match(css,/\.js:not\(\.pause-motion\) \.chapter-scenery\{animation:chapter-dive/);
  assert.match(css,/animation-timeline:--chapter-shot/);assert.match(css,/animation:visual-dive/);
  assert.match(css,/\.card:focus-within.*animation:none/);
  assert.match(css,/@media\(prefers-reduced-motion:no-preference\)/);
});

test('signal journey has three original concept scenes, a native timeline, and static fallbacks',()=>{
  for(const s of ['signal-player','signal-stream','signal-world'])assert.match(html,new RegExp('signal-slide '+s));
  assert.match(html,/Original concept · not gameplay/);assert.match(html,/no network measurement/);assert.match(html,/Not a live mesh or production service/);
  assert.match(css,/\.signal-screen\{display:grid;gap:12px\}/);assert.match(css,/\.js:not\(\.pause-motion\) \.signal-stage\{position:relative;min-height:245vh/);
  assert.match(css,/animation-range:contain 0% contain 100%/);assert.match(css,/@keyframes signal-camera/);
  assert.match(css,/prefers-reduced-motion:no-preference\) and \(min-height:700px\) and \(min-width:360px\)/);
  assert.match(css,/clip-path:circle\(0% at 72% 51%\)/);assert.match(html,/href="#signal-details"/);assert.match(html,/id="signal-details" tabindex="-1"/);
});

test('cinematic reel adds noninteractive chapter progress and preserves mobile clearance',()=>{
  const rail=html.match(/<div class="signal-progress" aria-hidden="true">([\s\S]*?)<\/div>/)?.[1];assert.ok(rail);
  assert.deepEqual([...rail.matchAll(/<b>([^<]+)<\/b><i><\/i>/g)].map(m=>m[1]),['01 · Client','02 · Streaming','03 · World']);
  assert.doesNotMatch(rail,/<(?:a|button|input)|tabindex/);
  assert.match(css,/\.signal-progress\{display:none\}/);
  assert.match(css,/grid-template-rows:minmax\(0,1fr\) auto;gap:8px/);
  assert.match(css,/\.signal-progress\{display:grid;grid-area:2\/1;grid-template-columns:repeat\(3,minmax\(0,1fr\)\)/);
  assert.match(css,/animation-range:contain var\(--reel-from\) contain var\(--reel-to\)/);
  assert.match(css,/--reel-from:0%;--reel-to:32%/);assert.match(css,/--reel-from:32%;--reel-to:68%/);assert.match(css,/--reel-from:68%;--reel-to:100%/);
  assert.match(css,/max-width:800px\)\{\.js:not\(\.pause-motion\) \.signal-screen\{top:78px;height:min\(calc\(100svh - 90px\),600px\)/);
  assert.match(css,/@keyframes signal-copy-arrive\{from\{transform:translateY\(14px\) scale\(\.97\)\}to\{transform:none\}\}/);
});

test('hero hologram retains original artwork, concept labelling and camera motion fallback',()=>{
  assert.match(html,/class="hero-hologram" aria-hidden="true"/);assert.match(html,/class="hero-holo-art"/);assert.match(html,/Illustrative architecture/);
  assert.match(css,/hero-holo-flow\{.*animation:holo-flow/);assert.match(css,/\.pause-motion \.hero-hologram/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.hero-hologram/);
  assert.match(css,/max-width:850px\)\{\.hero\{padding-bottom:70px/);
});

test('creator blueprint selects one gamemode and toggles independent server and client examples',()=>{
  const source=script.slice(script.indexOf('// Browser-local creator illustration'),script.indexOf('const dimensionButtons='));
  const root={dataset:{}},summary={},name={};
  const button=(dataset)=>({dataset,attrs:{},setAttribute(k,v){this.attrs[k]=v},addEventListener(k,fn){this[k]=fn}});
  const modes=['reallife','sandbox','invalid'].map(key=>button({blueprintMode:key})),plugins=['inventory','jobs','hud','invalid'].map(key=>button({blueprintPlugin:key}));
  const ids={'#creator-blueprint':root,'#blueprint-mode-name':name,'#blueprint-summary-text':summary};
  runInNewContext(source,{document:{querySelector:s=>ids[s],querySelectorAll:s=>s==='[data-blueprint-mode]'?modes:plugins}});
  assert.equal(root.dataset.mode,'reallife');assert.equal(root.dataset.inventory,'on');assert.equal(root.dataset.jobs,'off');assert.equal(root.dataset.hud,'on');
  modes[1].click();assert.equal(root.dataset.mode,'sandbox');assert.equal(name.textContent,'Sandbox');assert.equal(modes[0].attrs['aria-pressed'],'false');assert.equal(modes[1].attrs['aria-pressed'],'true');
  plugins[0].click();plugins[1].click();plugins[2].click();assert.equal(root.dataset.inventory,'off');assert.equal(root.dataset.jobs,'on');assert.equal(root.dataset.hud,'off');
  assert.match(summary.textContent,/Custom sandbox · server: Jobs · client: None selected\. Planned example only/);
  modes[2].click();plugins[3].click();assert.equal(root.dataset.mode,'sandbox');assert.equal(root.dataset.invalid,undefined);
  plugins[1].click();assert.match(summary.textContent,/server: None selected/);
  assert.match(html,/Illustration, not configuration syntax/);assert.match(html,/does not load or execute resources/);
  assert.match(css,/\.pause-motion \.blueprint-stack/);
});

test('fixed-memory paced concept switches layouts and keeps the 72-hour gate unverified',async()=>{
  assert.match(html,/id="soak-concept" data-layout="distributed"/);assert.match(html,/72 HOUR SOAK/);assert.match(html,/NOT VERIFIED/);assert.match(html,/without presenting a 600-tick sample as a completed soak/i);
  const {ids,soakLayouts}=simulate();await flush();soakLayouts[1].events.click();assert.equal(ids['#soak-concept'].dataset.layout,'clustered');assert.equal(ids['#soak-stage'].dataset.layout,'clustered');assert.equal(ids['#soak-p99'].textContent,'17.7 ms');assert.equal(ids['#soak-max'].textContent,'28.091 ms');assert.equal(ids['#soak-overruns'].textContent,'0');assert.equal(soakLayouts[1].attrs['aria-pressed'],'true');assert.match(ids['#soak-caption'].textContent,/zero deadline overruns/);assert.match(ids['#soak-caption'].textContent,/72-hour gate remains open/);
  assert.match(css,/@keyframes soak-orbit/);assert.match(css,/\.pause-motion \.soak-orbit/);assert.match(css,/prefers-reduced-motion:reduce\)\{\.soak-orbit/);
});

test('fixed-memory paced evidence is revision-pinned and distinguishes capacity from execution',async()=>{
  const {ids}=simulate();await flush();const s=snapshot.soakEvidence,panel=ids['#status'].children.find(x=>x.className==='benchmark soak-panel');assert.ok(panel);assert.equal(s.ticks,600);assert.equal(s.maxTicks,7776000);assert.equal(s.histogramBuckets,1002);assert.deepEqual(s.layouts.map(x=>[x.layout,x.p99UpperMs,x.overruns]),[['Distributed',9.5,0],['Clustered',17.7,0]]);const cards=panel.children.find(x=>x.className==='soak-evidence-grid');assert.equal(cards.children.length,2);assert.ok(panel.children.some(x=>x.textContent===s.limitations));assert.ok(panel.children.some(x=>x.href?.endsWith(snapshot.coreCommit+'/docs/performance.md')));
  const data={...snapshot,soakEvidence:{...snapshot.soakEvidence,sourceCommit:'0'.repeat(40)}};const {ids:stale}=simulate({data});await flush();assert.ok(!stale['#status'].children.some(x=>x.className==='benchmark soak-panel'));
});

test('evidence signal separates reported fixtures, failed exact CI and verified gates',async()=>{
  const {ids}=simulate();await flush();
  const journey=ids['#status'].children.find(x=>x.className==='evidence-journey');
  assert.ok(journey);assert.equal(journey.attrs['aria-labelledby'],'evidence-journey-title');assert.equal(journey.children[0].children[0].children[1].id,'evidence-journey-title');
  const rail=journey.children.find(x=>x.className==='evidence-rail');assert.equal(rail.children.length,3);
  assert.equal(rail.children[0].children[1].textContent,snapshot.currentNodeTests.passed+' / '+snapshot.currentNodeTests.total+' Node tests passed');assert.match(rail.children[0].children[2].textContent,/prior revision; no fresh native build/);
  assert.equal(rail.children[1].dataset.state,snapshot.coreCi.conclusion||snapshot.coreCi.status);
  assert.match(rail.children[1].children[2].textContent,new RegExp(snapshot.coreCommit.slice(0,7)));
  assert.equal(rail.children[2].children[1].textContent,snapshot.milestones.filter(x=>x.status==='verified').length+' milestones');
  assert.match(journey.children.at(-1).textContent,/LOCAL FIXTURE ≠ VERIFIED RELEASE/);
  assert.match(evidenceCss,/@keyframes evidence-scan/);assert.match(evidenceCss,/\.pause-motion \.evidence-rail::before/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.evidence-rail::before/);
});

test('observed independent CI matrix stays separate from local fixture results',async()=>{
  const {ids}=simulate();await flush();const journey=ids['#status'].children.find(x=>x.className==='evidence-journey');const matrix=journey.children.find(x=>x.className==='ci-matrix');assert.ok(matrix);assert.equal(matrix.attrs['aria-labelledby'],'ci-matrix-title');
  const grid=matrix.children.find(x=>x.className==='ci-matrix-grid');assert.equal(grid.children.length,2);assert.deepEqual(grid.children.map(x=>x.children[0].textContent),['Native Rust','Node fixtures']);const jobs=grid.children.flatMap(x=>x.children.filter(c=>c.className==='ci-job'));assert.equal(jobs.length,4);
  for(const [i,j] of jobs.entries()){assert.equal(j.dataset.result,'failure');assert.ok(j.href.endsWith('/job/'+snapshot.coreCi.matrix.jobs[i].id));assert.equal(j.children[1].textContent,'No step summaries returned');assert.equal(j.children[2].textContent,'Logs unavailable (404)');assert.match(j.attrs['aria-label'],/^(Native Rust|Node fixtures) · (Linux|Windows) · failure/);}
  assert.equal(new Set(jobs.map(j=>j.attrs['aria-label'])).size,4);
  const artifacts=matrix.children.find(x=>x.className==='ci-artifacts');assert.equal(artifacts.children[0].textContent,'0 artifacts listed');assert.match(artifacts.children[1].textContent,/Expected native artifacts: 6/);assert.match(matrix.children.at(-1).href,new RegExp(snapshot.coreCommit+'/docs/verification.md$'));
  const m=snapshot.coreCi.matrix;for(const invalid of [{...m,sourceCommit:'0'.repeat(40)},{...m,runId:'1'},{...m,jobs:m.jobs.slice(0,3)},{...m,jobs:[m.jobs[0],m.jobs[0],...m.jobs.slice(2)]},{...m,artifactsListed:-1}]){const {ids:bad}=simulate({data:{...snapshot,coreCi:{...snapshot.coreCi,matrix:invalid}}});await flush();assert.ok(!bad['#status'].children.find(x=>x.className==='evidence-journey').children.some(x=>x.className==='ci-matrix'));assert.ok(!bad['#status'].children.find(x=>x.className==='docs-panel').children.find(x=>x.className==='docs-grid').children.some(x=>x.href.endsWith('/docs/verification.md')));}
  assert.match(evidenceCss,/\.pause-motion \.ci-job::after/);assert.match(evidenceCss,/prefers-reduced-motion:reduce\)\{\.ci-job::after/);
});

test('retained Rust profiles are marked historical after the Node-only increment',async()=>{
  const {ids}=simulate();await flush();
  for(const name of ['soak','inspector','replay']){
    const panel=ids['#status'].children.find(x=>x.className==='benchmark '+name+'-panel');assert.ok(panel);assert.match(panel.children[0].textContent,/Historical/);assert.match(panel.children[2].textContent,/not rerun/);
  }
});

