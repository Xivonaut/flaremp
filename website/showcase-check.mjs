import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import {makePreview} from './make-preview.mjs';
const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const source=read('showcase.js'),html=read('index.html'),summary=read('status-summary.js'),snapshot=JSON.parse(read('status.json'));
const cases={streaming:['near','wide'],sync:['predict','reconcile','smooth','interpolate','hold'],mesh:['a','prepare','blocked','b'],world:['a','b','planned'],sdk:['preflight','lifecycle','runtime']};
const attr={streaming:'interest',sync:'sync',mesh:'mesh',world:'dimension',sdk:'sdk'};
const defaults={streaming:'near',sync:'predict',mesh:'a',world:'a',sdk:'preflight'};
const decode=s=>s.replace(/&amp;/g,'&').replace(/&quot;/g,'"').replace(/&#39;/g,"'").replace(/&lt;/g,'<').replace(/&gt;/g,'>');
const camel=s=>s.replace(/-([a-z])/g,(_,c)=>c.toUpperCase());
// A small DOM adapter parses the actual public markup. The application, controls,
// generated SVG and inline offline bundle run unmodified in the VM below.
function simulate({reduced=false,saveData=false,hash='',embedded,code=summary+'\n'+source,markup=html}={}){
  const events={},observers=[],frames=[],animations=[];let serial=0;
  const listen=(name,fn)=>(events[name]??=[]).push(fn),dispatch=(name,event={})=>{for(const f of events[name]||[])f(event)};
  class Element{
    constructor(tag='div',attributes={}){this.tagName=tag;this.attrs={...attributes};this.dataset={};for(const [k,v]of Object.entries(attributes))if(k.startsWith('data-'))this.dataset[camel(k.slice(5))]=v;this.children=[];this.parent=null;this._text='';this._html='';this.hidden='hidden'in attributes;this.style={};this.events={};this.animationCalls=[];this.classes=new Set((attributes.class||'').split(/\s+/).filter(Boolean));this.classList={add:k=>this.classes.add(k),remove:k=>this.classes.delete(k),contains:k=>this.classes.has(k),toggle:(k,on)=>{if(on??!this.classes.has(k))this.classes.add(k);else this.classes.delete(k)}};}
    get className(){return [...this.classes].join(' ')}
    get textContent(){return this._text+this.children.map(c=>c.textContent).join(' ')}
    set textContent(value){this._text=String(value);this.children=[];this._html=String(value)}
    get innerHTML(){return this._html}
    set innerHTML(value){this._html=value;this.children=[];this._text='';parse(value,this)}
    append(n){n.parent=this;this.children.push(n)}
    getAttribute(k){return this.attrs[k]??null}
    setAttribute(k,v){this.attrs[k]=String(v);if(k.startsWith('data-'))this.dataset[camel(k.slice(5))]=String(v)}
    removeAttribute(k){delete this.attrs[k]}
    get hash(){return this.attrs.href?.startsWith('#')?this.attrs.href:''}
    matches(selector){const attrs=[...selector.matchAll(/\[([\w-]+)(\^?=)?(?:"([^"]*)")?\]/g)];const plain=selector.replace(/\[[^\]]+\]/g,'');const tag=plain.match(/^[\w-]+/)?.[0],id=plain.match(/#([\w-]+)/)?.[1];if(tag&&tag!==this.tagName||id&&this.attrs.id!==id)return false;for(const m of plain.matchAll(/\.([\w-]+)/g))if(!this.classes.has(m[1]))return false;for(const [,name,op,value]of attrs){const actual=this.getAttribute(name);if(actual===null||op==='='&&actual!==value||op==='^='&&!actual.startsWith(value))return false;}return true;}
    querySelectorAll(selector){const alternatives=selector.split(',').map(s=>s.trim().replace(/>/g,' > ').split(/\s+/));const matchesChain=(node,parts)=>{let i=parts.length-1;if(!node.matches(parts[i--]))return false;while(i>=0){const direct=parts[i]==='>';if(direct)i--;node=node.parent;if(!direct)while(node&&!node.matches(parts[i]))node=node.parent;if(!node||!node.matches(parts[i--]))return false;}return true;};const out=[];const walk=n=>{for(const c of n.children){if(alternatives.some(p=>matchesChain(c,p)))out.push(c);walk(c)}};walk(this);return out;}
    querySelector(s){return this.querySelectorAll(s)[0]||null}
    closest(s){for(let n=this;n;n=n.parent)if(s==='[hidden]'?n.hidden:n.matches(s))return n;return null}
    addEventListener(k,f){(this.events[k]??=[]).push(f)}
    fire(k,event={}){for(const f of this.events[k]||[])f(event)}
    focus(){this.focused=true}
    scrollIntoView(){this.scrolled=true}
    animate(values,options){const animation={node:this,values,options,cancelled:false,cancel(){this.cancelled=true}};this.animationCalls.push(animation);animations.push(animation);return animation}
    getBoundingClientRect(){return this.closest('[hidden]')?{top:0,bottom:0,width:0,height:0}:{top:0,bottom:450,width:800,height:450}}
  }
  function parse(markup,parent){const stack=[parent],voids=new Set(['img','meta','link','br','hr','input','source','wbr']);for(const m of markup.matchAll(/<!--[\s\S]*?-->|<![^>]*>|<\/?[\w-]+\b[^>]*>|[^<]+/g)){const token=m[0];if(token.startsWith('<!'))continue;if(token.startsWith('</')){const name=token.slice(2).split(/[\s>]/)[0];while(stack.length>1){const n=stack.pop();if(n.tagName===name)break;}continue;}if(token[0]==='<'){const tag=token.match(/^<([\w-]+)/)[1],attrs={};for(const a of token.matchAll(/\s([\w-]+)(?:="([^"]*)")?/g))attrs[a[1]]=decode(a[2]??'');const n=new Element(tag,attrs);stack.at(-1).append(n);if(!voids.has(tag)&&!token.endsWith('/>'))stack.push(n);}else stack.at(-1)._text+=decode(token);}}
  const root=new Element('html');root.innerHTML=markup;
  const get=selector=>root.querySelector(selector);
  const media={matches:reduced,addEventListener:(k,f)=>listen('media',f)},connection={saveData,addEventListener:(k,f)=>listen('connection',f)};
  const videos=root.querySelectorAll('video');for(const v of videos){v.paused=true;v.readyState=2;v.duration=9.48;v.currentTime=0;v.loads=0;v.plays=0;v.load=()=>v.loads++;v.pause=()=>v.paused=true;v.play=()=>{v.paused=false;v.plays++;return Promise.resolve()};}
  const hero=get('#harbor-video'),shell=get('#hero-stage');if(shell){shell.offsetHeight=900;shell.getBoundingClientRect=()=>({top:-window.scrollY,bottom:900-window.scrollY,height:900,width:1440});}
  class Observer{constructor(fn,options){this.fn=fn;this.options=options;this.targets=[];observers.push(this)}observe(n){this.targets.push(n)}unobserve(n){this.targets=this.targets.filter(t=>t!==n)}}
  const document={documentElement:root,hidden:false,querySelector:s=>s==='#embedded-status'?(embedded===undefined?null:{textContent:embedded}):get(s),querySelectorAll:s=>root.querySelectorAll(s),addEventListener:listen};
  const window={matchMedia:()=>media,navigator:{connection},location:{hash},innerWidth:1440,innerHeight:900,scrollY:0,IntersectionObserver:Observer,addEventListener:listen,requestAnimationFrame:fn=>{frames.push(fn);return ++serial}};
  const fetches=[];runInNewContext(code,{document,window,fetch:async(...a)=>{fetches.push(a);return{ok:true,json:async()=>snapshot}}});
  return {root,get,document,window,media,connection,events,dispatch,observers,frames,animations,hero,films:videos.filter(v=>v!==hero),fetches,click(attribute,key){const b=get(`[data-${attribute}="${key}"]`);assert.ok(b,attribute+'/'+key);b.fire('click');return b;},drain(){let count=0;while(frames.length){if(++count>40)throw Error('unbounded RAF');frames.shift()();}}};
}
const flush=()=>new Promise(resolve=>setImmediate(resolve));
function select(ui,name){ui.window.location.hash='#tech-'+name;ui.dispatch('hashchange');return ui.get(`[data-state-panel="${name}"]`)}
const modelContext={};runInNewContext(source+'\nglobalThis.models=FlareShowcase',modelContext);const models=modelContext.models;

test('public feature scenes use isolated original geometry, readable labels and no retired motion modules',()=>{
  const ui=simulate();assert.equal(ui.root.querySelectorAll('.showcase-feature').length,5);
  const ids=ui.root.querySelectorAll('[id]').map(n=>n.attrs.id);assert.equal(ids.length,new Set(ids).size,'all public SVG and HTML ids are unique');
  for(const name of Object.keys(cases)){const frame=ui.get(`[data-feature-scene="${name}"]`);assert.equal(frame.querySelectorAll('svg').length,1);assert.equal(frame.querySelectorAll('img').length,0);assert.ok(frame.querySelector('.concept-scene-key').textContent.trim());}
  assert.doesNotMatch(html,/<(?:script|link)[^>]+(?:object-motion|scene-motion|movement-compare)/);assert.doesNotMatch(source,/FlareObjectMotion|FlarePeopleMotion|FlareSceneMotion|createElement\('canvas'\)/);
  assert.match(html,/Public development · release not available/);assert.match(html,/href="https:\/\/github.com\/Xivonaut\/flaremp"[^>]*>Public source on GitHub/);
  assert.equal(ui.root.querySelectorAll('.operator-fact').length,7);assert.match(html,/Locally tested foundations and development targets\. Public server releases are planned\./);
});
test('without JavaScript every first scene has its complete labeled semantic state',()=>{
  for(const [name,key]of Object.entries(defaults)){const model=models.feature(name,key);const segment=html.split(`data-feature="${name}"`)[1].split('<article class="showcase-feature"')[0];assert.ok(segment.includes(model.scene),name+' static scene');assert.ok(segment.includes(model.html),name+' static state');}
  assert.match(read('showcase.css'),/\.interactive-controls\{display:none!important\}/);assert.match(read('showcase.css'),/\.feature-stage \.state-summary\{position:absolute!important/);
});
test('all real selection controls change scene geometry and semantic content with matching counts, members and one writer',()=>{
  const ui=simulate();for(const [name,keys]of Object.entries(cases)){select(ui,name);const panel=ui.get(`[data-state-panel="${name}"]`),scene=ui.get(`[data-feature-scene="${name}"]`),outputs=new Set(),drawings=new Set();for(const key of keys){ui.click(attr[name],key);assert.equal(panel.dataset.state,key);assert.equal(scene.dataset.state,key);outputs.add(panel.innerHTML);drawings.add(scene.innerHTML);assert.equal(ui.root.querySelectorAll(`[data-${attr[name]}]`).filter(b=>b.attrs['aria-pressed']==='true').length,1);
    if(name==='streaming'){const count=key==='near'?3:5;assert.equal(panel.querySelectorAll('[data-included="true"]').length,count);assert.equal(scene.querySelectorAll('[data-visible="true"]').length,count);assert.equal(panel.querySelectorAll('[data-example-object]').length,6);assert.match(panel.textContent,new RegExp(count+' of 6'));}
    if(name==='mesh'){const writers=panel.querySelectorAll('[data-writer="true"]');assert.equal(writers.length,1);assert.equal(writers[0].dataset.region,key==='b'?'b':'a');assert.equal(scene.querySelector('[data-scene-owner]').dataset.sceneOwner,key==='b'?'b':'a');}
    if(name==='world'){assert.equal(scene.querySelectorAll('[data-scene-member]').length,panel.querySelectorAll('[data-example-member]').length);assert.deepEqual(scene.querySelectorAll('[data-scene-member]').map(n=>n.dataset.sceneMember),panel.querySelectorAll('[data-example-member]').map(n=>n.dataset.exampleMember));}
  }assert.equal(outputs.size,keys.length,name+' semantic outcomes');assert.equal(drawings.size,keys.length,name+' graphical outcomes');}
});
test('movement has distinct accepted/display relationships, correction direction, small smoothing and a stationary hold',()=>{
  const ui=simulate();select(ui,'sync');const marker=()=>ui.get('[data-feature-scene="sync"]').querySelector('[data-motion-marker]');
  ui.click('sync','predict');assert.equal(marker().dataset.displayPosition,'470');assert.ok(+marker().dataset.enterX<0);assert.match(ui.get('[data-state-panel="sync"]').textContent,/not confirmed/);
  ui.click('sync','reconcile');assert.equal(marker().dataset.displayPosition,'300');assert.equal(marker().dataset.enterX,'200');assert.match(ui.get('[data-state-panel="sync"]').textContent,/rejected estimate/);
  ui.click('sync','smooth');assert.equal(marker().dataset.enterX,'50');assert.match(ui.get('[data-state-panel="sync"]').textContent,/accepted state is already fixed/);
  ui.click('sync','interpolate');assert.equal(marker().dataset.displayPosition,'325');assert.match(ui.get('[data-state-panel="sync"]').textContent,/two received states/);
  ui.click('sync','hold');assert.equal(marker().dataset.enterX,'0');assert.equal(marker().dataset.displayPosition,'230');assert.match(ui.get('[data-state-panel="sync"]').textContent,/No newer update received/);assert.match(ui.get('[data-state-panel="sync"]').textContent,/does not invent a future/);
});
test('native fragment and role-alias navigation preserve selected states on back/forward changes',()=>{
  const ui=simulate({hash:'#tech-mesh'});ui.click('mesh','blocked');for(const hash of ['#tech-sync','#platform-server','#platform-creator','#tech-streaming','#tech-world','#tech-mesh']){ui.window.location.hash=hash;ui.dispatch('hashchange');const expected=models.featureForHash(hash);assert.deepEqual(ui.root.querySelectorAll('[data-feature]').filter(p=>!p.hidden).map(p=>p.dataset.feature),[expected]);assert.ok(ui.get(`[data-feature="${expected}"]`).focused);}
  assert.equal(ui.get('[data-state-panel="mesh"]').dataset.state,'blocked');assert.match(ui.get('#mesh-caption').textContent,/A is the only active writer/);
});
test('scroll position changes the visible feature while hover and focus preview its scene',()=>{
  const ui=simulate(),links=ui.root.querySelectorAll('[data-scroll-feature]'),steps=ui.root.querySelectorAll('[data-story-feature]'),items=ui.root.querySelectorAll('[data-scroll-feature],[data-story-feature]');
  assert.equal(links.length,5);assert.equal(steps.length,17);
  assert.deepEqual(links.map(link=>link.attrs.id),['tech-streaming','tech-sync','tech-mesh','tech-world','tech-sdk']);
  for(const name of Object.keys(cases)){assert.match(html,new RegExp(`href="#feature-panel-${name}" id="tech-${name}"`));assert.equal(ui.get('#tech-'+name).hash,'#tech-'+name);}
  assert.equal(ui.root.querySelectorAll('.feature-detail').length,5);
  assert.ok(ui.root.querySelectorAll('.feature-detail').every(detail=>!('open'in detail.attrs)));
  ui.get('#technology').getBoundingClientRect=()=>({top:-100,bottom:4000});
  let target=0;
  items.forEach((item,i)=>item.getBoundingClientRect=()=>({top:350+(i-target)*240,bottom:590+(i-target)*240}));
  const scrollTo=(name,key)=>{target=items.indexOf(steps.find(step=>step.dataset.storyFeature===name&&step.dataset.storyState===key));ui.dispatch('scroll');ui.drain();};
  for(const name of Object.keys(cases))for(const key of cases[name]){scrollTo(name,key);assert.equal(ui.get('#feature-stage').dataset.active,name);assert.equal(ui.get(`[data-state-panel="${name}"]`).dataset.state,key);assert.equal(ui.get(`[data-feature-scene="${name}"]`).dataset.state,key);assert.equal(ui.root.querySelectorAll(`[data-${attr[name]}]`).filter(button=>button.attrs['aria-pressed']==='true')[0].dataset[camel(attr[name])],key);}
  scrollTo('mesh','blocked');
  assert.deepEqual(ui.root.querySelectorAll('[data-feature]').filter(panel=>!panel.hidden).map(panel=>panel.dataset.feature),['mesh']);
  assert.equal(ui.get('#tech-mesh').attrs['aria-current'],'true');
  assert.equal(ui.get('[data-state-panel="mesh"]').dataset.state,'blocked');
  assert.equal(ui.get('[data-story-feature="mesh"][data-story-state="blocked"]').attrs['aria-current'],'step');
  assert.match(ui.get('[data-feature-scene="mesh"] .scene-state-overlay').textContent,/Handover blocked.*A remains the only writer/);
  assert.equal(ui.window.location.hash,'');
  const runtime=ui.get('[data-story-feature="sdk"][data-story-state="runtime"]');
  runtime.fire('mouseenter');assert.equal(ui.get('#feature-stage').dataset.active,'mesh','scrolling does not trigger a stray pointer preview');
  runtime.fire('focus');
  assert.equal(ui.get('#feature-stage').dataset.active,'sdk');
  assert.equal(ui.get('[data-state-panel="sdk"]').dataset.state,'runtime');
  assert.ok(ui.get('[data-feature-scene="sdk"]').querySelector('svg'));
  ui.dispatch('resize');ui.drain();assert.equal(ui.get('#feature-stage').dataset.active,'sdk','hover remains the preview until pointer leaves');
  runtime.fire('blur');ui.drain();
  assert.equal(ui.get('#feature-stage').dataset.active,'mesh');
  ui.get('#tech-world').fire('focus');assert.equal(ui.get('#feature-stage').dataset.active,'world');
  scrollTo('sdk','preflight');assert.equal(ui.get('#feature-stage').dataset.active,'sdk','scroll takes ownership back from focus');
  scrollTo('world','b');assert.equal(ui.get('#feature-stage').dataset.active,'world');assert.equal(ui.get('[data-state-panel="world"]').dataset.state,'b');
  ui.get('#motion-toggle').fire('click');const before=ui.animations.length;scrollTo('sdk','runtime');
  assert.equal(ui.get('#feature-stage').dataset.active,'sdk');assert.equal(ui.animations.length,before);
  assert.match(ui.get('[data-feature-scene="sdk"] .scene-state-overlay').textContent,/Runtime planned/);
});
test('scroll-selected mobile states stay visible in their horizontal control rail',()=>{
  const ui=simulate(),buttons=ui.root.querySelectorAll('[data-sync]'),rail=buttons[0].closest('.choices');
  Object.defineProperty(rail,'clientWidth',{get:()=>rail.closest('[data-feature]').hidden?0:180});
  rail.scrollWidth=buttons.length*95;rail.scrollLeft=0;
  rail.getBoundingClientRect=()=>({left:0,right:180});
  buttons.forEach((button,index)=>button.getBoundingClientRect=()=>({left:index*95-rail.scrollLeft,right:(index+1)*95-rail.scrollLeft}));
  ui.get('#technology').getBoundingClientRect=()=>({top:-100,bottom:4000});
  const items=ui.root.querySelectorAll('[data-scroll-feature],[data-story-feature]');
  const hold=ui.get('[data-story-feature="sync"][data-story-state="hold"]');
  items.forEach(item=>item.getBoundingClientRect=()=>item===hold?{top:600,bottom:840}:{top:1000,bottom:1240});
  assert.equal(rail.clientWidth,0,'Movement controls start inside a hidden feature');
  ui.window.innerWidth=390;ui.window.scrollY=720;ui.dispatch('scroll');ui.drain();
  assert.equal(rail.scrollLeft,295,'the fifth selected state is fully revealed');
  assert.equal(buttons[4].attrs['aria-pressed'],'true');
  assert.equal(ui.window.scrollY,720,'revealing the control does not scroll the page');
  ui.click('sync','predict');assert.equal(rail.scrollLeft,0,'earlier states remain reachable');
});
test('pause, reduced motion, Save Data and hidden tabs retain identical complete outcomes and cancel finite transitions',()=>{
  for(const mode of ['paused','reduced','saveData','hidden']){const ui=simulate({reduced:mode==='reduced',saveData:mode==='saveData'});if(mode==='paused')ui.get('#motion-toggle').fire('click');if(mode==='hidden'){ui.document.hidden=true;ui.dispatch('visibilitychange');}const before=ui.animations.length;for(const [name,keys]of Object.entries(cases))for(const key of keys){select(ui,name);ui.click(attr[name],key);assert.equal(ui.get(`[data-state-panel="${name}"]`).innerHTML,models.feature(name,key).html);const drawing=ui.get(`[data-feature-scene="${name}"]`);assert.equal(drawing.innerHTML.replace('<div class="scene-state-overlay" aria-hidden="true"><strong></strong><span></span></div>',''),models.feature(name,key).scene);assert.ok(drawing.querySelector('.scene-state-overlay').textContent.trim());}assert.equal(ui.animations.length,before);}
  const ui=simulate();ui.click('interest','wide');const running=ui.animations.filter(a=>!a.cancelled);assert.ok(running.length);ui.document.hidden=true;ui.dispatch('visibilitychange');assert.ok(running.every(a=>a.cancelled));assert.match(ui.get('[data-state-panel="streaming"]').textContent,/5 of 6/);
});
test('visible changes are finite, replayable, staggered and cancel prior work without changing the model',()=>{
  const ui=simulate();select(ui,'sync');ui.click('sync','reconcile');const first=ui.animations.filter(a=>!a.cancelled),before=ui.animations.length;assert.ok(first.some(a=>a.node.dataset.motionMarker!==undefined));ui.click('sync','reconcile');assert.ok(first.every(a=>a.cancelled));assert.ok(ui.animations.length>before);assert.ok(ui.animations.every(a=>a.options.duration>=700&&a.options.duration+a.options.delay<=1200&&!a.options.iterations));
  // A queued finish from a cancelled generation must not orphan the current one.
  for(const a of first)a.onfinish?.();const current=ui.animations.filter(a=>!a.cancelled);ui.get('#motion-toggle').fire('click');assert.ok(current.every(a=>a.cancelled));assert.equal(ui.get('[data-state-panel="sync"]').dataset.state,'reconcile');
});
test('platform gamemodes, world/plugin boundaries and the separate planned reference server stay explicit',()=>{
  const ui=simulate();assert.equal(ui.root.querySelectorAll('[data-life]').length,0);assert.equal(ui.get('#reallife-story').querySelector('a').attrs.href,'./reference-server.html');assert.match(ui.get('#reallife-story').textContent,/separate project|planned reference server/i);assert.equal(ui.get('.hero-down').attrs.href,'#technology');
  assert.equal(ui.root.querySelectorAll('.creator-workbench').length,0,'the rejected creator selector is absent');
  assert.match(ui.get('#creators').textContent,/Create your own server concept/);
  ui.click('dimension','planned');assert.match(ui.get('[data-state-panel="world"]').textContent,/No members assigned.*planned/s);ui.click('sdk','runtime');assert.match(ui.get('[data-state-panel="sdk"]').textContent,/Not available.*not available/s);assert.match(ui.get('[data-state-panel="sdk"]').textContent,/No public runtime or activation/);
  const ref=read('reference-server.html');assert.match(ref,/canonical" href="https:\/\/reallife.flaremp.net\/"/);assert.match(ref,/Built on FLAREMP · planned server · no public access/);assert.doesNotMatch(ref,/showcase\.(js|css)|object-motion|<video/);
  const r=simulate({markup:ref,code:read('reference-server.js')});for(const key of ['work','civic','home']){r.click('life',key);assert.equal(r.get('#reference-state').dataset.theme,key);assert.match(r.get('#reference-caption').textContent,/· planned for our Reallife server$/);}assert.match(r.get('#reference-image').src||r.get('#reference-image').attrs.src,/urban-aerial-v2/);
});
test('licensed media still defers network and honors hidden, pause and data-saving gates',async()=>{
  const ui=simulate();ui.drain();assert.equal(ui.hero.loads,0);assert.ok(ui.films.every(v=>v.loads===0));ui.window.scrollY=160;ui.dispatch('scroll');ui.dispatch('scroll');assert.equal(ui.frames.length,1);ui.drain();assert.equal(ui.hero.loads,1);assert.ok(ui.hero.currentTime>2);const first=ui.hero.currentTime;ui.hero.seeking=true;ui.window.scrollY=260;ui.dispatch('scroll');ui.drain();assert.equal(ui.hero.currentTime,first);ui.hero.seeking=false;ui.hero.fire('seeked');ui.drain();assert.ok(ui.hero.currentTime>first);
  ui.observers.find(o=>o.targets.includes(ui.films[0])).fn(ui.films.map(target=>({target,isIntersecting:true,intersectionRatio:.5})));await flush();assert.ok(ui.films.filter(v=>!v.paused).length<=1);ui.document.hidden=true;ui.dispatch('visibilitychange');ui.drain();assert.ok(ui.films.every(v=>v.paused));const saved=simulate({saveData:true});saved.window.scrollY=160;saved.dispatch('scroll');saved.drain();assert.equal(saved.hero.loads,0);
});
test('portable preview executes its actual inline scenes and all selections without runtime requests or retired animation code',async()=>{
  const preview=makePreview({html,css:{'showcase.css':read('showcase.css')},script:read('site.js'),snapshot});assert.doesNotMatch(preview,/<video\b|<script[^>]+src=|href="\.\/development.html|<link rel="stylesheet"/);assert.match(preview,/href="https:\/\/flaremp.net\/reference-server.html"/);
  const inline=preview.match(/<script>\s*([\s\S]*?)<\/script>/)[1],ui=simulate({code:inline,embedded:JSON.stringify(snapshot)});await flush();assert.equal(ui.fetches.length,0);assert.match(ui.get('#showcase-status').textContent,/Public development.*foundation verified/);assert.doesNotMatch(inline,/FlareObjectMotion|FlarePeopleMotion|FlareSceneMotion|plaza-walk\.mp4/);
  for(const [name,keys]of Object.entries(cases))for(const key of keys){select(ui,name);ui.click(attr[name],key);assert.equal(ui.get(`[data-state-panel="${name}"]`).dataset.state,key);assert.ok(ui.get(`[data-feature-scene="${name}"]`).querySelector('svg'));}
  ui.click('perspective','world');assert.match(ui.get('[data-perspective-photo="world"] img').attrs.src,/^data:image\/webp;base64,/);
  const schema=[...html.matchAll(/<script type="application\/ld\+json">\s*([\s\S]*?)<\/script>/g)].map(m=>JSON.parse(m[1])).find(s=>s['@type']==='FAQPage');const details=[...html.slice(html.indexOf('class="faq-list"')).matchAll(/<details><summary>(.*?)<\/summary><p>(.*?)<\/p><\/details>/g)];assert.equal(details.length,5);assert.deepEqual(schema.mainEntity.map(q=>[q.name,q.acceptedAnswer.text]),details.map(m=>[m[1],m[2]]));assert.throws(()=>makePreview({html,css:{},script:'',snapshot,showcaseScript:'</script>'}),/Unsafe/);
});
