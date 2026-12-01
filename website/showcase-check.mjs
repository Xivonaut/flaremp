import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import {makePreview} from './make-preview.mjs';
const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const source=read('showcase.js'),motionSource=read('object-motion/region-car.js'),html=read('index.html'),summary=read('status-summary.js'),snapshot=JSON.parse(read('status.json'));
function simulate({reduced=false,saveData=false,hash='',embedded,offscreen=false,imageFailure=false,code=summary+motionSource+source}={}){
  const elements=new Map(),buttons=[],events={},frames=[],timers=new Map(),observers=[],images=[],videos=[],cancelledFrames=new Set();let tick=0,clock=0,rafSerial=0;
  const listen=(key,fn)=>{const previous=events[key];events[key]=previous?(...args)=>{previous(...args);fn(...args)}:fn};
  class Element{
    constructor(tag='div'){this.tag=tag;this.children=[];this.parent=null;this.dataset={};this.attrs={};this.events={};this.style={};this.hidden=false;this._html='';this.textContent='';this.classes=new Set();this.classList={add:k=>this.classes.add(k),remove:k=>this.classes.delete(k),contains:k=>this.classes.has(k),toggle:(k,on)=>{if(on??!this.classes.has(k))this.classes.add(k);else this.classes.delete(k)}};this.focused=false;this.animationCalls=[];}
    set innerHTML(value){this._html=value;this.children=[];if(value.includes('data-perspective-photo=')){for(const m of value.matchAll(/data-perspective-photo="([^"]+)"[^>]*><img src="([^"]+)"/g)){const frame=new Element();frame.className='scene-frame';frame.dataset.perspectivePhoto=m[1];const photo=new Element('img');photo.src=m[2];frame.append(photo);this.append(frame)}for(const attr of ['perspective-title','perspective-caption']){const n=new Element();n.dataset[attr.replace(/-([a-z])/g,(_,c)=>c.toUpperCase())]='';this.append(n);}}}
    get innerHTML(){return this._html}
    get firstElementChild(){return this.children[0]}
    remove(){if(this.parent)this.parent.children=this.parent.children.filter(c=>c!==this);this.parent=null}
    insertBefore(node,before){if(node.parent)node.parent.children=node.parent.children.filter(c=>c!==node);const at=this.children.indexOf(before);node.parent=this;this.children.splice(at<0?this.children.length:at,0,node)}
    getContext(){if(this.tag!=='canvas')return null;if(this.context)return this.context;const ctx={setTransforms:[],draws:[],setTransform(...a){this.setTransforms.push(a)},drawImage(...a){this.draws.push(a)},getImageData(x,y,w,h){return {data:new Uint8ClampedArray(w*h*4)}},createImageData(w,h){return {data:new Uint8ClampedArray(w*h*4)}},createRadialGradient(){return {addColorStop(){}}}};for(const name of ['save','restore','translate','scale','rotate','clip','clearRect','beginPath','moveTo','lineTo','closePath','fill','rect','arc','fillRect','putImageData'])ctx[name]=()=>{};this.context=ctx;return ctx;}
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
    matches(selector){if(selector==='img'||selector==='canvas')return this.tag===selector;if(selector.startsWith('.'))return this.className?.split(' ').includes(selector.slice(1));const m=selector.match(/^\[data-([\w-]+)(?:="([^"]+)")?\]$/);if(!m)return false;const key=m[1].replace(/-([a-z])/g,(_,c)=>c.toUpperCase());return key in this.dataset&&(m[2]===undefined||this.dataset[key]===m[2])}
    querySelectorAll(selector){const found=[];for(const c of this.children){if(c.matches(selector))found.push(c);found.push(...c.querySelectorAll(selector))}return found}
    querySelector(selector){return this.querySelectorAll(selector)[0]||null}
    getBoundingClientRect(){if(this.closest('[hidden]'))return {top:0,bottom:0,left:0,right:0,width:0,height:0};return this.rect||{top:0,bottom:450,left:0,right:800,width:800,height:450}}
  }
  const get=selector=>{if(!elements.has(selector))elements.set(selector,new Element());return elements.get(selector)};
  const datasetName=name=>name.replace(/-([a-z])/g,(_,c)=>c.toUpperCase());
  for(const match of html.matchAll(/<button\b([^>]*)>/g)){const b=new Element('button');for(const a of match[1].matchAll(/([\w-]+)="([^"]*)"/g)){b.attrs[a[1]]=a[2];if(a[1].startsWith('data-'))b.dataset[datasetName(a[1].slice(5))]=a[2];if(a[1]==='id')elements.set('#'+a[2],b);}buttons.push(b);}
  const panels=['streaming','sync','mesh','world','sdk'].map(name=>{const panel=get(`[data-feature="${name}"]`);panel.dataset.feature=name;const id={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'}[name],frame=get('#'+id+'-demo');const photo=new Element('img');photo.src='./'+({streaming:'urban-street-v2.webp',sync:'urban-street-v2.webp',mesh:'urban-street-v2.webp',world:'urban-plaza-v2.webp',sdk:'urban-creator-v2.webp'}[name]);photo.loading='lazy';frame.append(photo);panel.append(frame);if(offscreen)frame.rect={top:1800,bottom:2250,left:0,right:800,width:800,height:450};return panel});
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
  const document={documentElement:root,hidden:false,querySelector:s=>s==='#embedded-status'?(embedded===undefined?null:{textContent:embedded}):get(s),querySelectorAll:queryAll,createElement:tag=>{const node=new Element(tag);if(tag==='video'){videos.push(node);node.currentTime=0;node.paused=true;node.play=()=>{node.paused=false;node.onplaying?.();return Promise.resolve()};node.pause=()=>{node.paused=true};node.load=()=>{};}return node;},addEventListener:listen,removeEventListener(){},currentScript:null};
  const window={matchMedia:()=>media,navigator:{connection},location:{hash},innerWidth:1440,innerHeight:900,scrollY:0,IntersectionObserver:Observer,addEventListener:listen,requestAnimationFrame:f=>{const id=++rafSerial;const callback=now=>{if(!cancelledFrames.has(id))f(now??clock)};callback.id=id;frames.push(callback);return id},setTimeout:f=>{timers.set(++tick,f);return tick},clearTimeout:id=>timers.delete(id)};
  const fetches=[];class FakeImage extends Element{constructor(){super('img');images.push(this)}set src(url){this._src=url;queueMicrotask(()=>imageFailure?this.onerror?.():this.onload?.())}get src(){return this._src}}
  const cancelAnimationFrame=id=>cancelledFrames.add(id);
  runInNewContext(code,{document,window,IntersectionObserver:Observer,Image:FakeImage,Path2D:class{},URL,requestAnimationFrame:window.requestAnimationFrame,cancelAnimationFrame,performance:{now:()=>clock},fetch:async(...a)=>{fetches.push(a);return {ok:true,json:async()=>snapshot}}});
  const click=(attr,key)=>{const b=buttons.find(b=>b.getAttribute('data-'+attr)===key);assert.ok(b,attr+'/'+key);b.fire('click');return b};
  return {elements,get,buttons,panels,links,root,document,window,events,frames,timers,observers,hero,films,fetches,media,connection,click,images,videos,cancelledFrames,advance(ms){clock+=ms;for(const fn of frames.splice(0))fn(clock)},drain(){let n=0;while(frames.length){if(++n>50)throw Error('unbounded RAF');this.advance(500)}}};
}
const flush=()=>new Promise(resolve=>setImmediate(resolve));
const frameMap={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'};
const cases={streaming:['near','wide'],sync:['predict','reconcile','smooth','interpolate','hold'],mesh:['a','prepare','blocked','b']};
const endpoints={a:'0.000',prepare:'0.460',blocked:'0.360',b:'1.000',predict:'0.740',reconcile:'0.340',smooth:'0.480',interpolate:'0.780',hold:'0.250',near:'0.900',wide:'0.900'};
async function select(ui,name){ui.window.location.hash='#tech-'+name;ui.events.hashchange();await flush();return ui.get('#'+frameMap[name]+'-demo')}

test('public scenes use the original street object, remove district/camera controls and expose public development honestly',()=>{
  assert.doesNotMatch(html,/<svg\b|class="scene-overlay"|data-readout=|data-object-id=|data-member-id=|data-position=/);
  assert.doesNotMatch(source,/FlareScenes|FlareSceneMotion|createElementNS|data-object-id|data-member-id/);
  assert.doesNotMatch(html,/<script src="\.\/scene-motion.js"|<link rel="stylesheet" href="\.\/scene-motion.css"/);
  assert.equal((html.match(/<article class="showcase-feature"/g)||[]).length,5);
  for(const name of ['streaming','sync','mesh']){const part=html.split('id="tech-'+name+'"')[1].split('</article>')[0];assert.match(part,/<img src="\.\/urban-street-v2.webp"/)}
  assert.match(html,/<script src="\.\/object-motion\/region-car.js" defer>/);assert.doesNotMatch(html,/<script src="\.\/object-motion\/plaza-people.js"/);
  assert.match(html,/Public development · release not available/);assert.match(html,/href="https:\/\/github.com\/Xivonaut\/flaremp"[^>]*>Public source on GitHub/);
});
test('the actual object module reuses raster plates and yields distinct object states on a fixed background',async()=>{
  const ui=simulate();await flush();ui.drain();
  for(const [kind,states]of Object.entries(cases).filter(([kind])=>kind!=='sync')){const frame=await select(ui,kind),controller=ui.window.FlareObjectMotion.mount(frame);await controller.ready;
    for(const key of states){controller.seek(key,0);const start=frame.dataset.objectPosition;controller.seek(key,1);assert.equal(frame.dataset.objectState,key);assert.equal(frame.dataset.objectPosition,endpoints[key]);assert.notEqual(start,endpoints[key]);assert.equal(frame.dataset.objectVisible,key==='near'?'false':'true');}
    const canvas=frame.querySelector('canvas');assert.ok(canvas);assert.ok(canvas.context.setTransforms.every(a=>a.join(',')==='1,0,0,1,0,0'));assert.equal(frame.style.transform,undefined);assert.equal(frame.querySelectorAll('img').length,1);
  }
  assert.equal(ui.images.filter(i=>/urban-street-v2.webp|coupe-clean-patch.webp/.test(i.src)).length,2,'three car stages share one source/patch load');
  const frame=ui.get('#sync-demo'),controller=ui.window.FlareObjectMotion.mount(frame);
  controller.seek('reconcile',.64);const advanced=+frame.dataset.objectPosition;controller.seek('reconcile',.651);assert.ok(+frame.dataset.objectPosition<advanced-.3);
  controller.seek('hold',.55);const held=frame.dataset.objectPosition;controller.seek('hold',.95);assert.equal(frame.dataset.objectPosition,held);
});
test('Movement compares independent client/server positions, distinct causal phases and accessible checkpoints',async()=>{
  const ui=simulate(),frame=await select(ui,'sync'),controller=ui.window.FlareObjectMotion.mount(frame);await controller.ready;
  assert.ok(frame.classes.has('has-movement-comparison'));assert.equal(frame.querySelectorAll('canvas').length,2);
  assert.deepEqual(frame.querySelectorAll('.movement-comparison-title').map(n=>n.textContent),['Client display','Server accepted']);
  const checks=frame.querySelectorAll('.movement-comparison-checkpoint');assert.deepEqual(checks.map(b=>b.textContent),['Start','Key moment','Result']);
  const phases={predict:'Prediction leads',reconcile:'Estimate rejected',smooth:'Small offset',interpolate:'Between A and B',hold:'Delivery interrupted'};
  for(const key of cases.sync){ui.click('sync',key);checks[1].fire('click');assert.equal(frame.dataset.comparePhase,phases[key]);assert.notEqual(frame.dataset.clientPosition,frame.dataset.serverPosition);assert.equal(checks[1].attrs['aria-pressed'],'true');checks[0].fire('click');assert.equal(frame.dataset.clientPosition,frame.dataset.serverPosition);checks[2].fire('click');if(['predict','reconcile','smooth'].includes(key))assert.equal(frame.dataset.clientPosition,frame.dataset.serverPosition);else assert.ok(+frame.dataset.clientPosition<+frame.dataset.serverPosition);}
  controller.seek('reconcile',.64);const overshoot=+frame.dataset.clientPosition;controller.seek('reconcile',.647);assert.ok(overshoot-Number(frame.dataset.clientPosition)>.6);assert.equal(frame.dataset.clientPosition,frame.dataset.serverPosition);
  controller.seek('hold',.58);const held=frame.dataset.clientPosition,server=+frame.dataset.serverPosition;controller.seek('hold',1);assert.equal(frame.dataset.clientPosition,held);assert.ok(+frame.dataset.serverPosition>server);
  for(const options of [{reduced:true},{saveData:true}]){const quiet=simulate(options),f=await select(quiet,'sync');quiet.click('sync','hold');assert.equal(f.dataset.objectMotion,'still');assert.equal(f.dataset.comparePhase,'Delivery interrupted');assert.notEqual(f.dataset.clientPosition,f.dataset.serverPosition);const buttons=f.querySelectorAll('.movement-comparison-checkpoint');buttons[2].fire('click');assert.equal(f.dataset.comparePhase,'Still waiting');}
});
test('same-click replay cancels previous work and region controls keep one planned owner',async()=>{
  const ui=simulate(),frame=await select(ui,'mesh');ui.drain();
  for(const key of cases.mesh){ui.click('mesh',key);assert.equal(frame.dataset.objectOwner,key==='b'?'b':'a');assert.equal(frame.dataset.objectMotion,'playing');ui.drain();assert.equal(frame.dataset.objectPosition,endpoints[key]);ui.click('mesh',key);assert.equal(frame.dataset.objectMotion,'playing');assert.notEqual(frame.dataset.objectPosition,endpoints[key]);const before=ui.cancelledFrames.size;ui.click('mesh',key);assert.ok(ui.cancelledFrames.size>before);ui.drain();}
  ui.click('mesh','blocked');assert.match(ui.get('#mesh-caption').textContent,/brakes.*Region A keeps authority/);ui.click('mesh','b');assert.match(ui.get('#mesh-caption').textContent,/Region B alone.*Planned concept/);
});
test('actual controls select object states while paused/reduced, leaving the planned SDK honest and static',async()=>{
  for(const reduced of [false,true]){const ui=simulate({reduced});if(!reduced)ui.get('#motion-toggle').fire('click');await flush();
    for(const [attr,kind]of [['sync','sync'],['mesh','mesh'],['interest','streaming']]){const frame=await select(ui,kind);for(const key of cases[kind]){ui.click(attr,key);assert.equal(frame.dataset.objectState,key);if(kind==='sync'){assert.notEqual(frame.dataset.clientPosition,frame.dataset.serverPosition);assert.ok(frame.dataset.comparePhase);}else assert.equal(frame.dataset.objectPosition,endpoints[key]);assert.equal(frame.dataset.objectMotion,'still');assert.equal(ui.buttons.filter(b=>b.getAttribute('data-'+attr)!==undefined&&b.attrs['aria-pressed']==='true').length,1);}}
    assert.match(ui.get('#interest-caption').textContent,/remains visible farther/);
    for(const name of ['world','sdk']){const frame=await select(ui,name);assert.equal(frame.querySelector('canvas'),null)}
    ui.click('sdk','runtime');assert.match(ui.get('#sdk-caption').textContent,/remain planned/);
    for(const key of ['inventory','jobs','hud'])ui.click('blueprint-plugin',key);ui.click('blueprint-mode','sandbox');assert.match(ui.get('[data-blueprint-geometry]').textContent,/either starting district/);
  }
});
test('native hashes and offscreen object choices replay on entry with the latest retained selection',async()=>{
  const ui=simulate({hash:'#tech-mesh',offscreen:true});await flush();const frame=ui.get('#mesh-demo');assert.equal(frame.querySelector('canvas'),null,'offscreen objects stay on the original poster');ui.click('mesh','blocked');
  frame.rect={top:100,bottom:550,left:0,right:800,width:800,height:450};const entryObserver=ui.observers.find(o=>o.targets.length===5);entryObserver.fn([{target:frame,isIntersecting:true,intersectionRatio:.8}]);await flush();assert.equal(frame.dataset.objectState,'blocked');assert.equal(frame.dataset.objectMotion,'playing');
  for(const hash of ['#tech-sync','#platform-server','#platform-creator','#tech-streaming','#tech-world']){ui.window.location.hash=hash;ui.events.hashchange();const expected={'#platform-server':'mesh','#platform-creator':'sdk'}[hash]||hash.slice(6);assert.deepEqual(ui.panels.filter(p=>!p.hidden).map(p=>p.dataset.feature),[expected]);assert.ok(ui.get(`[data-feature="${expected}"]`).focused);}
  ui.window.location.hash='#tech-mesh';ui.events.hashchange();await flush();assert.equal(frame.dataset.objectState,'blocked');
});
test('object loading failure preserves the original and quiet/offscreen gates settle completed poses',async()=>{
  const ui=simulate(),frame=await select(ui,'mesh');ui.click('mesh','b');ui.get('#motion-toggle').fire('click');assert.equal(frame.dataset.objectMotion,'still');assert.equal(frame.dataset.objectPosition,'1.000');
  ui.get('#motion-toggle').fire('click');ui.click('mesh','blocked');ui.document.hidden=true;ui.events.visibilitychange();assert.equal(frame.dataset.objectMotion,'still');assert.equal(frame.dataset.objectPosition,'0.360');
  ui.document.hidden=false;ui.connection.saveData=true;ui.events.connection();ui.click('mesh','prepare');assert.equal(frame.dataset.objectMotion,'still');ui.connection.saveData=false;ui.events.connection();ui.click('mesh','a');ui.observers.find(o=>o.targets.length===1&&o.targets[0]===frame).fn([{target:frame,isIntersecting:false}]);assert.equal(frame.dataset.objectMotion,'still');
  const failed=simulate({imageFailure:true});await flush();assert.equal(failed.get('#interest-demo').querySelector('canvas'),null);assert.ok(failed.get('#interest-demo').querySelector('img'));
});
test('world choices retain the original still and honest descriptions without loading or promising people motion',async()=>{
  assert.doesNotMatch(source,/FlarePeopleMotion|peopleAssets|plaza-walk\.mp4|person walks/);
  for(const options of [{},{saveData:true},{reduced:true}]){const ui=simulate(options),frame=await select(ui,'world'),photo=frame.querySelector('img');
    for(const key of ['a','b','planned']){ui.click('dimension',key);await flush();assert.equal(frame.dataset.featureState,key);assert.equal(frame.querySelector('img'),photo);assert.match(photo.src,new RegExp(({a:'urban-plaza-v2.webp',b:'plaza-arrival.webp',planned:'plaza-quiet.webp'})[key]));assert.equal(frame.querySelector('canvas'),null);assert.equal(ui.videos.length,0);assert.equal(ui.buttons.filter(b=>b.getAttribute('data-dimension')!==undefined&&b.attrs['aria-pressed']==='true').length,1);}
    assert.match(ui.get('#dimension-caption').textContent,/planned.*not available/);
  }
});
test('licensed media still defers network and honors hidden, pause and data-saving gates',async()=>{
  const ui=simulate();ui.drain();assert.equal(ui.hero.loads,0);assert.ok(ui.films.every(v=>v.loads===0));
  ui.window.scrollY=160;ui.events.scroll();ui.events.scroll();assert.equal(ui.frames.length,1);ui.drain();assert.equal(ui.hero.loads,1);assert.ok(ui.hero.currentTime>2);const first=ui.hero.currentTime;
  ui.hero.seeking=true;ui.window.scrollY=260;ui.events.scroll();ui.drain();assert.equal(ui.hero.currentTime,first);ui.hero.seeking=false;ui.hero.fire('seeked');ui.drain();assert.ok(ui.hero.currentTime>first);
  const mediaObserver=ui.observers.find(o=>o.targets.includes(ui.films[0]));mediaObserver.fn(ui.films.map(target=>({target,isIntersecting:true,intersectionRatio:.5})));await flush();assert.ok(ui.films.filter(v=>!v.paused).length<=1);
  ui.document.hidden=true;ui.events.visibilitychange();ui.drain();assert.ok(ui.films.every(v=>v.paused));const before=ui.hero.currentTime;ui.window.scrollY=320;ui.events.scroll();ui.drain();assert.equal(ui.hero.currentTime,before);
  const saved=simulate({saveData:true});saved.window.scrollY=160;saved.events.scroll();saved.drain();assert.equal(saved.hero.loads,0);
});
test('portable object motion executes inline with embedded source/repair images and no runtime asset requests',async()=>{
  const preview=makePreview({html,css:{'showcase.css':read('showcase.css')},script:read('site.js'),snapshot});assert.doesNotMatch(preview,/<video\b|<script[^>]+src=|href="\.\/development.html|<link rel="stylesheet"/);
  const inline=preview.match(/<script>\s*([\s\S]*?)<\/script>/)[1],ui=simulate({code:inline,embedded:JSON.stringify(snapshot)});await flush();assert.equal(ui.fetches.length,0);assert.match(ui.get('#showcase-status').textContent,/Public development.*foundation verified/);
  assert.ok(ui.images.length>=2);assert.ok(ui.images.every(i=>i.src.startsWith('data:image/webp;base64,')));assert.ok(ui.get('#interest-demo').querySelector('canvas'));
  ui.click('interest','wide');ui.drain();assert.equal(ui.get('#interest-demo').dataset.objectVisible,'true');
  await select(ui,'world');ui.click('dimension','b');await flush();assert.equal(ui.videos.length,0);assert.match(ui.get('#dimension-demo').querySelector('img').src,/^data:image\/webp;base64,/);assert.doesNotMatch(inline,/FlarePeopleMotion|plaza-walk\.mp4/);
  const compared=await select(ui,'sync');ui.click('sync','hold');const moments=compared.querySelectorAll('.movement-comparison-checkpoint');moments[1].fire('click');assert.notEqual(compared.dataset.clientPosition,compared.dataset.serverPosition);assert.equal(compared.dataset.comparePhase,'Delivery interrupted');
  ui.click('life','home');assert.match(ui.get('[data-life-scene] img').src,/^data:image\/webp;base64,/);
  const schema=[...html.matchAll(/<script type="application\/ld\+json">\s*([\s\S]*?)<\/script>/g)].map(m=>JSON.parse(m[1])).find(s=>s['@type']==='FAQPage');const details=[...html.slice(html.indexOf('class="faq-list"')).matchAll(/<details><summary>(.*?)<\/summary><p>(.*?)<\/p><\/details>/g)];assert.equal(details.length,5);assert.deepEqual(schema.mainEntity.map(q=>[q.name,q.acceptedAnswer.text]),details.map(m=>[m[1],m[2]]));
  assert.throws(()=>makePreview({html,css:{},script:'',snapshot,objectMotionScript:'</script>'}),/Unsafe/);
});
