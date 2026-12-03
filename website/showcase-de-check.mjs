import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {runInNewContext} from 'node:vm';

const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const en=read('index.html'),de=read('index.de.html'),words=JSON.parse(read('showcase.de.json'));
const skip=new Set(['FLAREMP','FLAREMP.','01','02','03','04','05','3','DE','EN','Alex','Morgan','Sam','Riley','Taylor','Alex · Morgan · Sam','community-tools','1.0.0','world.read','events.publish','Stephan Leuzinger / Pexels','Deutsch']);
const texts=markup=>[...markup.replace(/<script\b[^>]*>[\s\S]*?<\/script>/g,'').replace(/<svg\b[^>]*>[\s\S]*?<\/svg>/g,'').matchAll(/>([^<>]+)</g)].map(m=>m[1].trim().replaceAll('&amp;','&')).filter(Boolean);

test('German showcase stays in sync with its English source and translations',()=>{
  const builder=new URL('build-showcase-de.mjs',import.meta.url);
  const current=spawnSync(process.execPath,[builder.pathname,'--check'],{encoding:'utf8'});
  assert.equal(current.status,0,current.stderr);
  const dir=mkdtempSync(join(tmpdir(),'flaremp-showcase-de-'));
  try{
    for(const name of ['build-showcase-de.mjs','index.html','index.de.html','showcase.de.json'])writeFileSync(join(dir,name),read(name));
    writeFileSync(join(dir,'index.html'),read('index.html').replace('Your idea.','Your new idea.'));
    const stale=spawnSync(process.execPath,[join(dir,'build-showcase-de.mjs'),'--check'],{encoding:'utf8'});
    assert.equal(stale.status,1);
    assert.match(stale.stderr,/German showcase is stale/);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('German showcase preserves a static translated default and language metadata',()=>{
  assert.match(de,/<html lang="de">/);
  assert.match(de,/<link rel="canonical" href="https:\/\/flaremp\.net\/index\.de\.html">/);
  assert.match(de,/<meta property="og:locale" content="de_DE">/);
  assert.match(de,/<a href="\.\/" lang="en" hreflang="en" aria-label="English">EN<\/a>/);
  assert.match(de,/FLAREMP-Konten sind freigeschaltet/);
  assert.match(de,/Keine Schreibberechtigung/);
  assert.match(de,/Keine öffentliche Laufzeit oder Aktivierung|keine öffentliche Plugin-Laufzeitumgebung/);
  assert.match(de,/href="\.\/reference-server\.de\.html"/);
  assert.match(de,/href="\.\/account\.html">Anmelden \/ Registrieren<\/a>/);
  assert.match(de,/href="\.\/development\.de\.html#progress"/);
  for(const key of new Set(texts(en)))assert.ok(words[key]||skip.has(key),`missing static translation: ${key}`);
  for(const [key,value] of Object.entries(words))assert.ok(value&&typeof value==='string',`empty translation: ${key}`);
  const jsonLd=[...de.matchAll(/<script type="application\/ld\+json">\s*([\s\S]*?)\s*<\/script>/g)].map(m=>JSON.parse(m[1]));
  const page=jsonLd[0]['@graph'].find(item=>item['@type']==='WebPage');
  assert.equal(page.inLanguage,'de');assert.equal(page.url,'https://flaremp.net/index.de.html');
  assert.match(jsonLd[1].mainEntity[0].name,/Was ist FLAREMP/);
  assert.match(read('sitemap.xml'),/<loc>https:\/\/flaremp\.net\/index\.de\.html<\/loc>/);
});

test('every selectable state has translated generated text',()=>{
  const ctx={};runInNewContext(read('showcase.js')+'\nglobalThis.models=FlareShowcase',ctx);
  const keys={streaming:['near','wide'],sync:['predict','reconcile','smooth','interpolate','hold'],mesh:['a','prepare','blocked','b'],world:['a','b','planned'],sdk:['preflight','lifecycle','runtime']};
  for(const [name,states] of Object.entries(keys))for(const state of states){
    const model=ctx.models.feature(name,state);
    for(const text of [...texts(model.html),...texts(model.scene),model.summary])assert.ok(words[text]||skip.has(text)||/^\d+$/.test(text),`${name}/${state}: missing ${text}`);
  }
  for(const key of ['player','server','world']){
    const model=ctx.models.perspective(key);
    assert.ok(words[model.title]);assert.ok(words[model.caption]);
  }
  assert.match(read('showcase-de.js'),/MutationObserver/);
  assert.doesNotMatch(read('showcase-de.js'),/fetch\(|localStorage|sessionStorage/);
});

test('German labels follow scene changes without network or stored preferences',()=>{
  const text=value=>({nodeType:3,textContent:value});
  const element=(children=[],attributes={})=>({nodeType:1,childNodes:children,getAttribute:key=>attributes[key]??null,setAttribute:(key,value)=>{attributes[key]=value}});
  const caption=text('No cutover occurred. A remains the only writer.');
  const body=element([caption]);
  let changed,observed;
  class MutationObserver{constructor(callback){changed=callback}observe(_target,options){observed=options} }
  const document={documentElement:{lang:'de'},body,getElementById:id=>id==='showcase-translations'?{textContent:JSON.stringify(words)}:null};
  runInNewContext(read('showcase-de.js'),{document,Node:{TEXT_NODE:3,ELEMENT_NODE:1},MutationObserver});
  assert.equal(caption.textContent,words['No cutover occurred. A remains the only writer.']);
  caption.textContent='After validated cutover, A gives up write permission.';
  changed([{type:'characterData',target:caption}]);
  assert.equal(caption.textContent,words['After validated cutover, A gives up write permission.']);
  const later=element([text('No members assigned')],{'aria-label':'Choose a perspective'});
  changed([{type:'childList',addedNodes:[later]}]);
  assert.equal(later.childNodes[0].textContent,'Keine Mitglieder zugeordnet');
  assert.equal(later.getAttribute('aria-label'),'Perspektive wählen');
  later.setAttribute('aria-label','Choose a perspective');
  changed([{type:'attributes',target:later,attributeName:'aria-label'}]);
  assert.equal(later.getAttribute('aria-label'),'Perspektive wählen');
  assert.ok(observed.attributeFilter.includes('aria-label'));
});
