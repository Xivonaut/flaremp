import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import {makePreview} from './make-preview.mjs';
const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const source=read('showcase.js'),html=read('index.html'),summary=read('status-summary.js'),snapshot=JSON.parse(read('status.json'));
const context={};runInNewContext(source+';this.scenes=FlareScenes;',context);const scenes=context.scenes;
const attributes=markup=>[...markup.matchAll(/<[^/!][^>]*>/g)].map(m=>[...m[0].matchAll(/\s([\w:-]+)="[^"]*"/g)].map(a=>a[1]));
function simulate({reduced=false,saveData=false,hash='',embedded}={}){
  const elements=new Map(),buttons=[],events={},frames=[],timers=new Map(),observers=[];let tick=0;
  class Element{
    constructor(){this.dataset={};this.attrs={};this.events={};this.style={};this.hidden=false;this.innerHTML='';this.textContent='';this.classes=new Set();this.classList={add:k=>this.classes.add(k),remove:k=>this.classes.delete(k),contains:k=>this.classes.has(k),toggle:(k,on)=>{if(on??!this.classes.has(k))this.classes.add(k);else this.classes.delete(k)}};this.focused=false;this.animations=0;}
    getAttribute(k){return this.attrs[k]}
    setAttribute(k,v){this.attrs[k]=v}
    removeAttribute(k){delete this.attrs[k]}
    addEventListener(k,f){(this.events[k]??=[]).push(f)}
    fire(k,event={}){for(const fn of this.events[k]||[])fn(event)}
    getAnimations(){return []}
    animate(){this.animations++;return {finish(){}}}
    focus(){this.focused=true}
    scrollIntoView(){this.scrolled=true}
    getBoundingClientRect(){return this.rect||{top:0,bottom:900,height:900}}
  }
  const get=selector=>{if(!elements.has(selector))elements.set(selector,new Element());return elements.get(selector)};
  const datasetName=name=>name.replace(/-([a-z])/g,(_,c)=>c.toUpperCase());
  for(const match of html.matchAll(/<button\b([^>]*)>/g)){const b=new Element();for(const a of match[1].matchAll(/([\w-]+)="([^"]*)"/g)){b.attrs[a[1]]=a[2];if(a[1].startsWith('data-'))b.dataset[datasetName(a[1].slice(5))]=a[2];if(a[1]==='id')elements.set('#'+a[2],b);}buttons.push(b);}
  const panels=['streaming','sync','mesh','world','sdk'].map(name=>{const p=get(`[data-feature="${name}"]`);p.dataset.feature=name;return p});
  const links=['streaming','sync','mesh','world','sdk'].map(name=>{const e=new Element();e.hash='#tech-'+name;return e});
  const root=get('html'),media={matches:reduced,addEventListener(k,f){events.media=f}},connection={saveData,addEventListener(k,f){events.connection=f}};
  const video=name=>{const v=get('#'+name);v.dataset.src='./'+name+'.mp4';v.paused=true;v.readyState=2;v.duration=9.48;v.currentTime=0;v.loads=0;v.plays=0;v.pauses=0;v.load=()=>v.loads++;v.pause=()=>{v.paused=true;v.pauses++};v.play=()=>{v.paused=false;v.plays++;return Promise.resolve()};return v};
  const hero=video('harbor-video'),films=[video('waterfront'),video('evening')];
  const shell=get('#hero-stage');shell.offsetHeight=900;shell.getBoundingClientRect=()=>({top:-window.scrollY,bottom:900-window.scrollY,height:900});
  class Observer{constructor(fn,options){this.fn=fn;this.options=options;this.targets=[];observers.push(this)}observe(n){this.targets.push(n)}unobserve(){}}
  const queryAll=selector=>{
    if(selector==='[data-feature]')return panels;
    if(selector==='.feature-nav a')return links;
    if(selector==='[data-scene-video]')return films;
    if(selector==='.community-photo,.creator-photo')return [get('.community-photo'),get('.creator-photo')];
    if(selector==='.scene-overlay,.creator-workbench,[data-perspective-focus]')return [...elements.values()].filter(e=>e.innerHTML.includes('<svg'));
    const m=selector.match(/^\[data-([\w-]+)\]$/);return m?buttons.filter(b=>datasetName(m[1]) in b.dataset):[];
  };
  const document={documentElement:root,hidden:false,querySelector:s=>s==='#embedded-status'?(embedded===undefined?null:{textContent:embedded}):get(s),querySelectorAll:queryAll,addEventListener:(k,f)=>events[k]=f};
  const window={matchMedia:()=>media,navigator:{connection},location:{hash},innerWidth:1440,innerHeight:900,scrollY:0,IntersectionObserver:Observer,addEventListener:(k,f)=>events[k]=f,requestAnimationFrame:f=>{frames.push(f);return frames.length},setTimeout:f=>{timers.set(++tick,f);return tick},clearTimeout:id=>timers.delete(id)};
  const fetches=[];
  runInNewContext(summary+source,{document,window,fetch:async(...a)=>{fetches.push(a);return {ok:true,json:async()=>snapshot}}});
  const click=(attr,key)=>{const b=buttons.find(b=>b.getAttribute('data-'+attr)===key);assert.ok(b,attr+'/'+key);b.fire('click');return b};
  return {elements,get,buttons,panels,links,root,document,window,events,frames,timers,observers,hero,films,fetches,media,connection,click,drain(){let n=0;while(frames.length){if(++n>20)throw Error('unbounded RAF');frames.shift()();}}};
}
const flush=()=>new Promise(resolve=>setImmediate(resolve));

test('public streaming registers image, radius, fixed numbered objects and exact included identities',()=>{
  for(const [position,range,ids] of [['downtown','near',[7,8]],['downtown','wide',[4,5,6,7,8]],['west','near',[1,4]],['west','wide',[1,4,7]]]){
    const model=scenes.streaming(range,position);
    assert.match(model.svg,/viewBox="0 0 280 180"/);assert.match(model.svg,/<image[^>]+urban-aerial-v2.webp[^>]+width="280" height="180"/);
    const actual=[...model.svg.matchAll(/data-object-id="(\d+)" data-included="true"/g)].map(m=>+m[1]);assert.deepEqual(actual,ids);
    assert.equal((model.svg.match(/data-object-id=/g)||[]).length,8);
    assert.deepEqual(Array.from(model.objects.filter(o=>Math.hypot(o.x-model.center.x,o.y-model.center.y)<=model.radius),o=>o.id),ids);
    assert.match(model.readout,new RegExp('<strong>'+ids.length+'<small>/8'));assert.match(model.readout,new RegExp(ids.join(' · ')));
  }
});
test('all 16 creator combinations render their selected modules in the matching server and client lanes',()=>{
  for(const mode of ['reallife','sandbox'])for(let bits=0;bits<8;bits++){
    const selection={mode,inventory:!!(bits&1),jobs:!!(bits&2),hud:!!(bits&4)},model=scenes.blueprint(selection);
    for(const key of ['inventory','jobs'])assert.equal(model.server.includes(`data-module="${key}"`),selection[key]);
    assert.equal(model.client.includes('data-module="hud"'),selection.hud);assert.doesNotMatch(model.server,/data-target="client"/);assert.doesNotMatch(model.client,/data-target="server"/);
    assert.equal((model.server.match(/data-module=/g)||[]).length,Number(selection.inventory)+Number(selection.jobs));
    if(selection.inventory){assert.match(model.server,/>Crate</);assert.match(model.server,/>Key</)}
    if(selection.jobs)assert.match(model.server,/Depot .*Pier/);
    if(!selection.inventory&&!selection.jobs)assert.match(model.server,/No server plugins selected/);
    if(!selection.hud)assert.match(model.client,/No client plugins selected/);
    assert.match(model.geometry,mode==='reallife'?/data-mode-shape="delivery-chain"/:/data-mode-shape="independent-starts"/);
  }
});
test('movement, ownership, membership and package choices have different stable explanatory geometries',()=>{
  const movement=['predict','reconcile','smooth','interpolate','hold'].map(k=>scenes.movement(k));
  assert.deepEqual(movement.map(m=>m.svg.match(/data-movement-shape="([^"]+)"/)[1]),['forecast','return','converge','between','stop']);
  assert.match(movement[1].svg,/M623 323L657 357M657 323L623 357/);assert.match(movement[2].svg,/M230 280L620 345M370 330L620 345M505 380L620 345/);assert.match(movement[3].svg,/data-display-point="390,311"/);assert.match(movement[4].svg,/data-empty-slot="true"/);
  for(const key of ['a','prepare','blocked','b']){const m=scenes.regions(key);assert.equal((m.svg.match(/data-authority-owner=/g)||[]).length,1);assert.match(m.svg,new RegExp('data-authority-owner="'+(key==='b'?'b':'a')+'"'));if(key==='prepare')assert.match(m.svg,/data-preparing="b"/);if(key==='blocked')assert.match(m.svg,/data-barrier="true"/);}
  for(const [key,ids] of [['a',['A1','A2','A3']],['b',['B1','B2']],['planned',[]]]){const m=scenes.groups(key);assert.deepEqual([...m.readout.matchAll(/data-member-id="([^"]+)"/g)].map(m=>m[1]),ids);if(key==='planned'){assert.doesNotMatch(m.svg,/data-active-group/);assert.match(m.svg,/PREPARE EVENT/);assert.match(m.svg,/CLOSE EVENT/);}else assert.match(m.svg,new RegExp('data-active-group="'+key+'"'));}
  assert.deepEqual(['preflight','lifecycle','runtime'].map(k=>scenes.packages(k).svg.match(/data-package-shape="([^"]+)"/)[1]),['document','sequence','closed']);
  assert.match(scenes.packages('lifecycle').svg,/>Start<.*>Tick<.*>Stop</);
  assert.equal(new Set(['work','civic','home'].map(k=>scenes.life(k).asset)).size,3);
});
test('renderer instances have unique marker IDs, valid references and no duplicate SVG attributes',()=>{
  const markup=[scenes.movement().svg,scenes.regions('prepare').svg,scenes.groups().svg,scenes.packages('lifecycle').svg,scenes.perspective('player').svg,scenes.perspective('server').svg].join('');
  const ids=[...markup.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);assert.equal(ids.length,new Set(ids).size);
  for(const ref of markup.matchAll(/url\(#([^\)]+)\)/g))assert.ok(ids.includes(ref[1]));
  for(const names of attributes(markup))assert.equal(names.length,new Set(names).size,'duplicate SVG attribute');
});
test('actual public controls replace geometry and modules, preserve selections and stay operational while paused',()=>{
  for(const reduced of [false,true]){
    const ui=simulate({reduced});ui.drain();if(!reduced)ui.click('interest','wide');
    if(!reduced)ui.get('#motion-toggle').fire('click');
    const initial=ui.get('[data-diagram="sync"]').innerHTML;
    for(const key of ['reconcile','smooth','interpolate','hold','predict']){ui.click('sync',key);assert.notEqual(ui.get('[data-diagram="sync"]').innerHTML,initial);}
    ui.click('position','west');ui.click('interest','near');assert.match(ui.get('[data-diagram="streaming"]').innerHTML,/data-player-center="55,55"/);assert.match(ui.get('[data-readout="streaming"]').innerHTML,/1 · 4/);
    for(const key of ['inventory','jobs','hud'])ui.click('blueprint-plugin',key);
    ui.click('blueprint-mode','sandbox');assert.match(ui.get('[data-blueprint-geometry]').innerHTML,/independent-starts/);assert.doesNotMatch(ui.get('[data-server-modules]').innerHTML,/data-module="inventory"/);assert.match(ui.get('[data-server-modules]').innerHTML,/data-module="jobs"/);assert.doesNotMatch(ui.get('[data-client-modules]').innerHTML,/data-module="hud"/);
    ui.click('signal-view','cinematic');const a=ui.get('[data-perspective-focus]').innerHTML;ui.click('perspective','server');assert.notEqual(ui.get('[data-perspective-focus]').innerHTML,a);assert.equal(ui.get('#signal-stage').dataset.view,'cinematic');ui.click('signal-view','reading');assert.equal(ui.get('#signal-stage').dataset.view,'reading');
    assert.equal(ui.get('[data-diagram="sync"]').animations,0);
  }
});
test('direct hashes, native link selection and history reveal exactly one correct feature',()=>{
  const ui=simulate({hash:'#tech-world'});assert.deepEqual(ui.panels.filter(p=>!p.hidden).map(p=>p.dataset.feature),['world']);
  for(const hash of ['#tech-sync','#platform-server','#platform-creator','#tech-streaming','#tech-world']){ui.window.location.hash=hash;ui.events.hashchange();const expected=scenes.featureForHash(hash);assert.deepEqual(ui.panels.filter(p=>!p.hidden).map(p=>p.dataset.feature),[expected]);assert.ok(ui.get(`[data-feature="${expected}"]`).focused);}
  const link={hash:'#tech-mesh',closest:()=>null};ui.events.click({target:{closest:()=>link}});assert.deepEqual(ui.panels.filter(p=>!p.hidden).map(p=>p.dataset.feature),['mesh']);
});
test('public media defers network, coalesces real-frame seeking and pauses for hidden tabs, motion and save data',async()=>{
  const ui=simulate();ui.drain();assert.equal(ui.hero.loads,0);assert.ok(ui.films.every(v=>v.loads===0));
  ui.window.scrollY=160;ui.events.scroll();ui.events.scroll();assert.equal(ui.frames.length,1);ui.drain();assert.equal(ui.hero.loads,1);assert.ok(ui.hero.currentTime>2);const first=ui.hero.currentTime;
  ui.hero.seeking=true;ui.window.scrollY=260;ui.events.scroll();ui.drain();assert.equal(ui.hero.currentTime,first);ui.hero.seeking=false;ui.hero.fire('seeked');ui.drain();assert.ok(ui.hero.currentTime>first);
  ui.observers[0].fn(ui.films.map(target=>({target,isIntersecting:true,intersectionRatio:.5})));await flush();assert.equal(ui.films.filter(v=>!v.paused).length,1);
  ui.document.hidden=true;ui.events.visibilitychange();ui.drain();assert.ok(ui.films.every(v=>v.paused));const before=ui.hero.currentTime;ui.window.scrollY=320;ui.events.scroll();ui.drain();assert.equal(ui.hero.currentTime,before);
  ui.document.hidden=false;ui.connection.saveData=true;ui.events.connection();ui.drain();assert.ok(ui.films.every(v=>v.paused));assert.equal(ui.hero.currentTime,before);
  ui.connection.saveData=false;ui.events.connection();ui.get('#motion-toggle').fire('click');ui.drain();assert.ok(ui.films.every(v=>v.paused));ui.hero.fire('error');assert.ok(!ui.hero.classes.has('is-ready'));
  const saved=simulate({saveData:true});saved.window.scrollY=160;saved.events.scroll();saved.drain();saved.observers[0].fn([{target:saved.films[0],isIntersecting:true,intersectionRatio:1}]);assert.equal(saved.hero.loads,0);assert.equal(saved.films[0].loads,0);
});
test('public default HTML, synchronized FAQ and portable alternate states work without media or live requests',async()=>{
  assert.equal((html.match(/<article class="showcase-feature"/g)||[]).length,5);assert.equal((html.match(/data-movement-shape="forecast"/g)||[]).length,1);assert.match(html,/data-authority-owner="a"/);assert.match(html,/data-member-id="A1"/);assert.doesNotMatch(html,/<script src="\.\/site.js"/);
  const schema=[...html.matchAll(/<script type="application\/ld\+json">\s*([\s\S]*?)<\/script>/g)].map(m=>JSON.parse(m[1])).find(s=>s['@type']==='FAQPage');
  const details=[...html.slice(html.indexOf('class="faq-list"')).matchAll(/<details><summary>(.*?)<\/summary><p>(.*?)<\/p><\/details>/g)];assert.equal(details.length,5);assert.deepEqual(schema.mainEntity.map(q=>[q.name,q.acceptedAnswer.text]),details.map(m=>[m[1],m[2]]));
  const preview=makePreview({html,css:{'showcase.css':read('showcase.css')},script:read('site.js'),snapshot});assert.doesNotMatch(preview,/<video\b|<script[^>]+src=|href="\.\/development.html/);
  const inline=preview.match(/<script>\s*([\s\S]*?)<\/script>/)[1],ctx={};runInNewContext(inline+';this.scenes=FlareScenes;',ctx);
  assert.match(ctx.scenes.groups('b').svg,/<image href="data:image\/webp;base64,/);assert.match(ctx.scenes.life('home').svg,/<image href="data:image\/webp;base64,/);
  const ui=simulate({embedded:JSON.stringify(snapshot)});await flush();assert.equal(ui.fetches.length,0);assert.match(ui.get('#showcase-status').textContent,/foundation verified/);
  assert.throws(()=>makePreview({html,css:{'showcase.css':read('showcase.css')},script:'',snapshot,showcaseScript:'</script>'}),/Unsafe/);
});
