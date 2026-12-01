import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import {makePreview} from './make-preview.mjs';
const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const source=read('showcase.js'),motionSource=read('scene-motion.js'),html=read('index.html'),summary=read('status-summary.js'),snapshot=JSON.parse(read('status.json'));
function simulate({reduced=false,saveData=false,hash='',embedded,offscreen=false,code=summary+motionSource+source}={}){
  const elements=new Map(),buttons=[],events={},frames=[],timers=new Map(),observers=[];let tick=0;
  const listen=(key,fn)=>{const previous=events[key];events[key]=previous?(...args)=>{previous(...args);fn(...args)}:fn};
  class Element{
    constructor(tag='div'){this.tag=tag;this.children=[];this.parent=null;this.dataset={};this.attrs={};this.events={};this.style={};this.hidden=false;this._html='';this.textContent='';this.classes=new Set();this.classList={add:k=>this.classes.add(k),remove:k=>this.classes.delete(k),contains:k=>this.classes.has(k),toggle:(k,on)=>{if(on??!this.classes.has(k))this.classes.add(k);else this.classes.delete(k)}};this.focused=false;this.animationCalls=[];}
    set innerHTML(value){this._html=value;this.children=[];if(value.includes('data-perspective-photo=')){for(const m of value.matchAll(/data-perspective-photo="([^"]+)"[^>]*><img src="([^"]+)"/g)){const frame=new Element();frame.className='scene-frame';frame.dataset.perspectivePhoto=m[1];const photo=new Element('img');photo.src=m[2];frame.append(photo);this.append(frame)}for(const attr of ['perspective-title','perspective-caption']){const n=new Element();n.dataset[attr.replace(/-([a-z])/g,(_,c)=>c.toUpperCase())]='';this.append(n);}}}
    get innerHTML(){return this._html}
    get firstElementChild(){return this.children[0]}
    append(...nodes){for(const node of nodes){if(node.parent)node.parent.children=node.parent.children.filter(c=>c!==node);node.parent=this;this.children.push(node)}}
    replaceWith(node){if(!this.parent)throw Error('missing parent');const p=this.parent,i=p.children.indexOf(this);p.children[i]=node;node.parent=p;this.parent=null;}
    getAttribute(k){return this.attrs[k]}
    setAttribute(k,v){this.attrs[k]=v}
    removeAttribute(k){delete this.attrs[k]}
    addEventListener(k,f){(this.events[k]??=[]).push(f)}
    fire(k,event={}){for(const fn of this.events[k]||[])fn(event)}
    animate(values,options){const animation={values,options,cancelled:false,cancel(){this.cancelled=true}};this.animationCalls.push(animation);return animation}
    focus(){this.focused=true}
    scrollIntoView(){this.scrolled=true}
    closest(selector){for(let node=this;node;node=node.parent){if(selector==='[hidden]'&&node.hidden)return node;if(selector==='[data-feature]'&&node.dataset.feature)return node}return null}
    matches(selector){if(selector==='img')return this.tag==='img';if(selector.startsWith('.'))return this.className?.split(' ').includes(selector.slice(1));const m=selector.match(/^\[data-([\w-]+)(?:="([^"]+)")?\]$/);if(!m)return false;const key=m[1].replace(/-([a-z])/g,(_,c)=>c.toUpperCase());return key in this.dataset&&(m[2]===undefined||this.dataset[key]===m[2])}
    querySelectorAll(selector){const found=[];for(const c of this.children){if(c.matches(selector))found.push(c);found.push(...c.querySelectorAll(selector))}return found}
    querySelector(selector){return this.querySelectorAll(selector)[0]||null}
    getBoundingClientRect(){if(this.closest('[hidden]'))return {top:0,bottom:0,left:0,right:0,width:0,height:0};return this.rect||{top:0,bottom:450,left:0,right:800,width:800,height:450}}
  }
  const get=selector=>{if(!elements.has(selector))elements.set(selector,new Element());return elements.get(selector)};
  const datasetName=name=>name.replace(/-([a-z])/g,(_,c)=>c.toUpperCase());
  for(const match of html.matchAll(/<button\b([^>]*)>/g)){const b=new Element('button');for(const a of match[1].matchAll(/([\w-]+)="([^"]*)"/g)){b.attrs[a[1]]=a[2];if(a[1].startsWith('data-'))b.dataset[datasetName(a[1].slice(5))]=a[2];if(a[1]==='id')elements.set('#'+a[2],b);}buttons.push(b);}
  const panels=['streaming','sync','mesh','world','sdk'].map(name=>{const panel=get(`[data-feature="${name}"]`);panel.dataset.feature=name;const id={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name],frame=get('#'+id+'-demo');const photo=new Element('img');photo.src='./'+({streaming:'urban-aerial-v2.webp',sync:'urban-street-v2.webp',mesh:'urban-aerial-v2.webp',world:'urban-plaza-v2.webp',sdk:'urban-creator-v2.webp'}[name]);photo.loading='lazy';frame.append(photo);panel.append(frame);if(offscreen)frame.rect={top:1800,bottom:2250,left:0,right:800,width:800,height:450};return panel});
  const links=['streaming','sync','mesh','world','sdk'].map(name=>{const e=new Element('a');e.hash='#tech-'+name;return e});
  const root=get('html'),media={matches:reduced,addEventListener(k,f){listen('media',f)}},connection={saveData,addEventListener(k,f){listen('connection',f)}};
  const video=name=>{const v=get('#'+name);v.dataset.src='./'+name+'.mp4';v.paused=true;v.readyState=2;v.duration=9.48;v.currentTime=0;v.loads=0;v.plays=0;v.load=()=>v.loads++;v.pause=()=>{v.paused=true};v.play=()=>{v.paused=false;v.plays++;return Promise.resolve()};return v};
  const hero=video('harbor-video'),films=[video('waterfront'),video('evening')];
  const shell=get('#hero-stage');shell.offsetHeight=900;shell.getBoundingClientRect=()=>({top:-window.scrollY,bottom:900-window.scrollY,height:900,width:1440,left:0,right:1440});
  class Observer{constructor(fn,options){this.fn=fn;this.options=options;this.targets=[];observers.push(this)}observe(n){this.targets.push(n)}unobserve(){}}
  const queryAll=selector=>{
    if(selector==='[data-feature]')return panels;
    if(selector==='.feature-nav a')return links;
    if(selector==='[data-scene-video]')return films;
    if(selector==='.community-photo,.creator-photo')return [get('.community-photo'),get('.creator-photo')];
    const m=selector.match(/^\[data-([\w-]+)\]$/);return m?buttons.filter(b=>datasetName(m[1]) in b.dataset):[];
  };
  const document={documentElement:root,hidden:false,querySelector:s=>s==='#embedded-status'?(embedded===undefined?null:{textContent:embedded}):get(s),querySelectorAll:queryAll,createElement:tag=>new Element(tag),addEventListener:listen};
  const window={matchMedia:()=>media,navigator:{connection},location:{hash},innerWidth:1440,innerHeight:900,scrollY:0,IntersectionObserver:Observer,addEventListener:listen,requestAnimationFrame:f=>{frames.push(f);return frames.length},setTimeout:f=>{timers.set(++tick,f);return tick},clearTimeout:id=>timers.delete(id)};
  const fetches=[];
  runInNewContext(code,{document,window,IntersectionObserver:Observer,fetch:async(...a)=>{fetches.push(a);return {ok:true,json:async()=>snapshot}}});
  const click=(attr,key)=>{const b=buttons.find(b=>b.getAttribute('data-'+attr)===key);assert.ok(b,attr+'/'+key);b.fire('click');return b};
  return {elements,get,buttons,panels,links,root,document,window,events,frames,timers,observers,hero,films,fetches,media,connection,click,drain(){let n=0;while(frames.length){if(++n>20)throw Error('unbounded RAF');frames.shift()();}}};
}
const flush=()=>new Promise(resolve=>setImmediate(resolve));
const frameMap={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'};
const cases={streaming:['downtown-near','downtown-wide','west-near','west-wide'],sync:['predict','reconcile','smooth','interpolate','hold'],mesh:['a','prepare','blocked','b'],world:['a','b','planned'],sdk:['preflight','lifecycle','runtime']};
function show(ui,kind,key){const frame=ui.get('#'+frameMap[kind]+'-demo');frame.parent.hidden=false;const state=kind==='streaming'?{position:key.split('-')[0],range:key.split('-')[1]}:key;ui.window.FlareSceneMotion.show(frame,kind,state,{animate:true});return frame}

test('public scenes contain only accepted photographs, with no rejected diagrams, markers or readout slabs',()=>{
  assert.doesNotMatch(html,/<svg\b|class="scene-overlay"|data-readout=|data-object-id=|data-member-id=|data-movement-shape=/);
  assert.doesNotMatch(source,/FlareScenes|<svg|createElementNS|data-object-id|data-member-id/);
  assert.equal((html.match(/<article class="showcase-feature"/g)||[]).length,5);
  for(const asset of ['urban-aerial-v2.webp','urban-street-v2.webp','urban-plaza-v2.webp','urban-creator-v2.webp'])assert.ok(html.includes('src="./'+asset+'"'));
  assert.doesNotMatch(html.match(/id="interest-caption"[^>]*>([^<]+)/)[1],/\d|objects included|markers/);
  assert.match(html,/<script src="\.\/scene-motion.js" defer>/);assert.match(html,/<link rel="stylesheet" href="\.\/scene-motion.css">/);
});
test('all Astra camera takes have distinct final views and keep every photographic copy registered',()=>{
  const ui=simulate();let shotCount=0;
  for(const [kind,states]of Object.entries(cases)){
    const endings=[];
    for(const key of states){const frame=show(ui,kind,key),camera=frame.querySelector('.scene-motion-camera');assert.equal(frame.dataset.sceneState,key);assert.equal(frame.dataset.sceneMotion,'playing');endings.push(camera.style.transform);
      assert.equal(camera.children.length,kind==='mesh'?4:3);const photos=camera.querySelectorAll('img');assert.equal(photos.length,kind==='mesh'?4:3);assert.ok(photos.every(p=>p.src===photos[0].src));
      const take=camera.animationCalls.at(-1);assert.ok(take.options.duration>=1000&&take.options.duration<=2400);
      for(const f of take.values){shotCount++;const [,x,y,z]=f.transform.match(/translate\((-?[\d.]+)%, (-?[\d.]+)%\) scale\(([\d.]+)\)/).map((v,i)=>i?Number(v):v);assert.ok(x<=0.0001&&y<=0.0001&&x+100*z>=99.999&&y+100*z>=99.999,'photograph must cover frame');}
    }
    assert.equal(new Set(endings).size,states.length,kind+' distinct final crops');
  }
  assert.equal(shotCount,65);
});
test('region cuts preserve one owner and replay the same selected photographic movement',()=>{
  const ui=simulate();for(const key of cases.mesh){const frame=show(ui,'mesh',key);assert.equal(frame.dataset.sceneOwner,key==='b'?'b':'a');const camera=frame.querySelector('.scene-motion-camera'),old=camera.animationCalls.at(-1);show(ui,'mesh',key);assert.ok(old.cancelled);assert.equal(camera.animationCalls.at(-1).cancelled,false);}
  ui.click('mesh','blocked');assert.match(ui.get('#mesh-caption').textContent,/returns west.*Region A keeps authority/);
  ui.click('mesh','b');assert.match(ui.get('#mesh-caption').textContent,/Region B alone.*Planned concept/);
});
test('actual controls select the raster take and stay functional at stable final crops while paused or reduced',()=>{
  for(const reduced of [false,true]){const ui=simulate({reduced});ui.drain();if(!reduced)ui.get('#motion-toggle').fire('click');
    for(const [attr,kind]of [['sync','sync'],['mesh','mesh'],['dimension','world'],['sdk','sdk']])for(const key of cases[kind]){ui.click(attr,key);const frame=ui.get('#'+frameMap[kind]+'-demo');assert.equal(frame.dataset.sceneState,key);assert.equal(frame.dataset.sceneMotion,'still');assert.equal(ui.buttons.filter(b=>b.getAttribute('data-'+attr)!==undefined&&b.attrs['aria-pressed']==='true').length,1);}
    ui.click('position','west');ui.click('interest','wide');assert.equal(ui.get('#interest-demo').dataset.sceneState,'west-wide');assert.match(ui.get('#interest-caption').textContent,/West district.*wider view/);assert.doesNotMatch(ui.get('#interest-caption').textContent,/\d/);
    ui.click('life','home');assert.match(ui.get('[data-life-scene] img').src,/urban-aerial-v2.webp/);
    for(const key of ['inventory','jobs','hud'])ui.click('blueprint-plugin',key);ui.click('blueprint-mode','sandbox');assert.match(ui.get('[data-blueprint-geometry]').textContent,/either starting district/);assert.match(ui.get('[data-server-modules]').textContent,/Jobs/);assert.doesNotMatch(ui.get('[data-server-modules]').textContent,/Inventory/);assert.match(ui.get('[data-client-modules]').textContent,/No client plugins/);
  }
});
test('native hashes and offscreen theme choices replay on entry without resetting selections',()=>{
  const ui=simulate({hash:'#tech-world',offscreen:true});assert.deepEqual(ui.panels.filter(p=>!p.hidden).map(p=>p.dataset.feature),['world']);assert.equal(ui.get('#dimension-demo').dataset.sceneMotion,'still');
  const frame=ui.get('#dimension-demo');frame.rect={top:100,bottom:550,left:0,right:800,width:800,height:450};const entryObserver=ui.observers.find(o=>o.targets.length===5);entryObserver.fn([{target:frame,isIntersecting:true,intersectionRatio:.8}]);assert.equal(frame.dataset.sceneMotion,'playing');
  for(const hash of ['#tech-sync','#platform-server','#platform-creator','#tech-streaming','#tech-world']){ui.window.location.hash=hash;ui.events.hashchange();const expected={'#platform-server':'mesh','#platform-creator':'sdk'}[hash]||hash.slice(6);assert.deepEqual(ui.panels.filter(p=>!p.hidden).map(p=>p.dataset.feature),[expected]);assert.ok(ui.get(`[data-feature="${expected}"]`).focused);}
  ui.click('dimension','b');ui.window.location.hash='#tech-streaming';ui.events.hashchange();ui.window.location.hash='#tech-world';ui.events.hashchange();assert.equal(ui.get('#dimension-demo').dataset.sceneState,'b');
});
test('photographic takes stop at their committed end on pause, hidden tabs, data saving and offscreen exit',()=>{
  const ui=simulate(),frame=show(ui,'mesh','blocked'),camera=frame.querySelector('.scene-motion-camera'),end=camera.style.transform;
  ui.get('#motion-toggle').fire('click');assert.equal(frame.dataset.sceneMotion,'still');assert.equal(camera.style.transform,end);assert.ok(camera.animationCalls.at(-1).cancelled);
  ui.get('#motion-toggle').fire('click');show(ui,'mesh','b');ui.document.hidden=true;ui.events.visibilitychange();assert.equal(frame.dataset.sceneMotion,'still');
  ui.document.hidden=false;ui.connection.saveData=true;ui.events.connection();show(ui,'mesh','prepare');assert.equal(frame.dataset.sceneMotion,'still');
  ui.connection.saveData=false;ui.events.connection();show(ui,'mesh','a');ui.observers[0].fn([{target:frame,isIntersecting:false}]);assert.equal(frame.dataset.sceneMotion,'still');
});
test('licensed media still defers network and honors hidden, pause and data-saving gates',async()=>{
  const ui=simulate();ui.drain();assert.equal(ui.hero.loads,0);assert.ok(ui.films.every(v=>v.loads===0));
  ui.window.scrollY=160;ui.events.scroll();ui.events.scroll();assert.equal(ui.frames.length,1);ui.drain();assert.equal(ui.hero.loads,1);assert.ok(ui.hero.currentTime>2);const first=ui.hero.currentTime;
  ui.hero.seeking=true;ui.window.scrollY=260;ui.events.scroll();ui.drain();assert.equal(ui.hero.currentTime,first);ui.hero.seeking=false;ui.hero.fire('seeked');ui.drain();assert.ok(ui.hero.currentTime>first);
  for(const timer of ui.timers.values())timer();const mediaObserver=ui.observers.find(o=>o.targets.includes(ui.films[0]));mediaObserver.fn(ui.films.map(target=>({target,isIntersecting:true,intersectionRatio:.5})));await flush();assert.ok(ui.films.filter(v=>!v.paused).length<=1);
  ui.document.hidden=true;ui.events.visibilitychange();ui.drain();assert.ok(ui.films.every(v=>v.paused));const before=ui.hero.currentTime;ui.window.scrollY=320;ui.events.scroll();ui.drain();assert.equal(ui.hero.currentTime,before);
  const saved=simulate({saveData:true});saved.window.scrollY=160;saved.events.scroll();saved.drain();assert.equal(saved.hero.loads,0);
});
test('portable photographic motion and alternate views embed original raster bytes without runtime requests',async()=>{
  const preview=makePreview({html,css:{'showcase.css':read('showcase.css'),'scene-motion.css':read('scene-motion.css')},script:read('site.js'),snapshot});assert.doesNotMatch(preview,/<video\b|<script[^>]+src=|href="\.\/development.html|<link rel="stylesheet"/);
  const inline=preview.match(/<script>\s*([\s\S]*?)<\/script>/)[1],ui=simulate({code:inline,embedded:JSON.stringify(snapshot)});await flush();assert.equal(ui.fetches.length,0);assert.match(ui.get('#showcase-status').textContent,/foundation verified/);
  ui.click('life','home');assert.match(ui.get('[data-life-scene] img').src,/^data:image\/webp;base64,/);ui.click('signal-view','cinematic');const focus=ui.get('[data-perspective-focus]');assert.match(focus.querySelector('[data-perspective-photo="player"]').querySelector('img').src,/^data:image\/webp;base64,/);
  const schema=[...html.matchAll(/<script type="application\/ld\+json">\s*([\s\S]*?)<\/script>/g)].map(m=>JSON.parse(m[1])).find(s=>s['@type']==='FAQPage');const details=[...html.slice(html.indexOf('class="faq-list"')).matchAll(/<details><summary>(.*?)<\/summary><p>(.*?)<\/p><\/details>/g)];assert.equal(details.length,5);assert.deepEqual(schema.mainEntity.map(q=>[q.name,q.acceptedAnswer.text]),details.map(m=>[m[1],m[2]]));
  assert.throws(()=>makePreview({html,css:{},script:'',snapshot,sceneMotionScript:'</script>'}),/Unsafe/);
});
