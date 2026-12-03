/* Build a static German default, while the same dictionary localizes changed scene states. */
import {readFileSync,writeFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {dirname,join} from 'node:path';
const root=dirname(fileURLToPath(import.meta.url));
const source=readFileSync(join(root,'index.html'),'utf8');
const translations=JSON.parse(readFileSync(join(root,'showcase.de.json'),'utf8'));
const translated=new Set();
const escape=value=>value.replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;');
const decode=value=>value.replace(/&amp;/g,'&').replace(/&quot;/g,'"').replace(/&#39;/g,"'");
const replace=value=>{
  const key=decode(value.trim());
  if(!(key in translations))return value;
  translated.add(key);
  return value.replace(value.trim(),escape(translations[key]));
};
let html=source.replace(/(?<=>)[^<>]+(?=<)/g,replace);
html=html.replace(/\b(aria-label|alt|data-story-title|data-story-note)="([^"]*)"/g,(_match,attribute,value)=>`${attribute}="${replace(value)}"`);
html=html.replace('<html lang="en">','<html lang="de">');
html=html.replace('<link rel="canonical" href="https://flaremp.net/">','<link rel="canonical" href="https://flaremp.net/index.de.html">');
html=html.replaceAll('content="en_US"','content="de_DE"').replaceAll('content="https://flaremp.net/"','content="https://flaremp.net/index.de.html"');
html=html.replace('<meta property="og:locale" content="de_DE">','<meta property="og:locale" content="de_DE">\n<meta property="og:locale:alternate" content="en_US">');
const meta={
  'FLAREMP is a multiplayer platform in development. Creators will build their own gamemodes and community servers; AI-assisted creation is planned.':'FLAREMP ist eine Multiplayer-Plattform in Entwicklung. Creator sollen eigene Gamemodes und Community-Server gestalten; KI-gestützte Erstellung ist geplant.',
  'A multiplayer platform in development for creator-run worlds. AI-assisted creation is planned.':'Multiplayer-Plattform in Entwicklung für Welten von Creatorn. KI-gestützte Erstellung ist geplant.',
  'A multiplayer platform in development for creators and communities. AI-assisted creation is planned.':'Multiplayer-Plattform in Entwicklung für Creator und Communities. KI-gestützte Erstellung ist geplant.',
  'Independent multiplayer platform in development. AI-assisted gamemode creation is planned.':'Unabhängige Multiplayer-Plattform in Entwicklung. KI-gestützte Gamemode-Erstellung ist geplant.',
  'Multiplayer platform in development for creators and communities to build their own servers and gamemodes. AI-assisted creation is planned.':'Multiplayer-Plattform in Entwicklung für eigene Server und Gamemodes von Creatorn und Communities. KI-gestützte Erstellung ist geplant.',
  'FLAREMP is an AI-assisted gamemode platform in development for creators, streamers and communities to build their own server and custom game world.':'FLAREMP ist eine Multiplayer-Plattform in Entwicklung für Creator, Streamer und Communities mit eigenen Servern und Gamemodes. KI-Unterstützung ist geplant.',
  'Your idea. Your server. — FLAREMP':'Deine Idee. Dein Server. — FLAREMP',
  'An AI-assisted gamemode platform in development. A new way for creators, streamers and communities to build their own multiplayer world.':'Multiplayer-Plattform in Entwicklung für Creator und Communities. KI-gestützte Erstellung ist geplant.',
  'An AI-assisted gamemode platform in development for creators, streamers and communities.':'Multiplayer-Plattform in Entwicklung für Creator und Communities. KI-gestützte Erstellung ist geplant.',
  'Original Flare Bay harbor artwork at sunset — FLAREMP':'Originales Flare-Bay-Hafenbild bei Sonnenuntergang — FLAREMP',
  'Original Flare Bay harbor artwork at sunset':'Originales Flare-Bay-Hafenbild bei Sonnenuntergang',
  'Independent development project building an AI-assisted gamemode platform for creators, streamers and communities.':'Unabhängiges Entwicklungsprojekt für eine Multiplayer-Plattform. KI-Unterstützung für Gamemodes ist geplant.',
  'An AI-assisted gamemode platform in development for creators, streamers and communities to build their own server and custom gamemode.':'Multiplayer-Plattform in Entwicklung für Creator und Communities mit eigenen Servern und Gamemodes. KI-Unterstützung ist geplant.'
};
for(const [en,de] of Object.entries(meta))html=html.replaceAll(`content="${en}"`,`content="${de}"`);
html=html.replace(/(<script type="application\/ld\+json">\n)([\s\S]*?)(\n<\/script>)/g,(_whole,start,body,end)=>{
  const data=JSON.parse(body),walk=value=>{
    if(typeof value==='string')return translations[value]||meta[value]||value;
    if(Array.isArray(value))return value.map(walk);
    if(value&&typeof value==='object')return Object.fromEntries(Object.entries(value).map(([k,v])=>[k,walk(v)]));
    return value;
  };
  const localized=walk(data);
  if(localized['@graph']){
    const site=localized['@graph'].find(item=>item['@type']==='WebSite');
    if(site)site.inLanguage=['en','de'];
    const page=localized['@graph'].find(item=>item['@type']==='WebPage');
    if(page){page['@id']='https://flaremp.net/index.de.html#webpage';page.url='https://flaremp.net/index.de.html';page.inLanguage='de';}
  }
  return start+JSON.stringify(localized)+end;
});
html=html.replaceAll('href="./" aria-label="FLAREMP-Startseite"','href="./index.de.html" aria-label="FLAREMP-Startseite"');
html=html.replaceAll('href="./index.de.html" lang="de" hreflang="de" aria-label="Deutsch">DE</a>','href="./" lang="en" hreflang="en" aria-label="English">EN</a>');
html=html.replace('href="./reference-server.html"','href="./reference-server.de.html"').replace('href="./reference-server.de.html" lang="de" hreflang="de">Deutsch</a>','href="./reference-server.html" lang="en" hreflang="en">English</a>');
html=html.replaceAll('href="./development.html#progress"','href="./development.de.html#progress"');
html=html.replace('<script src="./showcase.js" defer></script>',`<script type="application/json" id="showcase-translations">${JSON.stringify(translations).replaceAll('<','\\u003c')}</script>\n<script src="./showcase.js" defer></script>\n<script src="./showcase-de.js" defer></script>`);
const output=join(root,'index.de.html');
if(process.argv.includes('--check')){
  if(readFileSync(output,'utf8')!==html){
    console.error('German showcase is stale; run node website/build-showcase-de.mjs');
    process.exitCode=1;
  }else console.log(`German showcase is current: ${translated.size} strings translated`);
}else{
  writeFileSync(output,html);
  console.log(`German showcase: ${translated.size} strings translated`);
}
