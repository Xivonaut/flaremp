import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const styles=['site.css','evidence.css','technology.css'];

function replaceOnce(source,needle,replacement){
  const first=source.indexOf(needle);
  if(first<0||source.indexOf(needle,first+needle.length)!==-1)throw Error('Unexpected preview template: '+needle);
  return source.slice(0,first)+replacement+source.slice(first+needle.length);
}

// Bundle only the tracked, original presentation and saved development snapshot.
// Reject raw-text closing tags; JSON is inert and escaped for the HTML parser.
export function makePreview({html,css,script,snapshot}){
  if(!snapshot||!Array.isArray(snapshot.milestones)||typeof snapshot.updated!=='string'||!Number.isFinite(Date.parse(snapshot.updated))||!(/^[a-f0-9]{40}$/).test(snapshot.coreCommit||''))throw Error('Invalid saved snapshot');
  if(typeof script!=='string'||/<\/script/i.test(script))throw Error('Unsafe inline script template');
  let result=html;
  for(const name of styles){const content=css[name];if(typeof content!=='string'||/<\/style/i.test(content))throw Error('Unsafe inline style template: '+name);result=replaceOnce(result,'<link rel="stylesheet" href="./'+name+'">','<style>\n'+content+'\n</style>');}
  const encoded=JSON.stringify(snapshot).replace(/</g,'\\u003c').replace(/>/g,'\\u003e').replace(/&/g,'\\u0026');
  result=replaceOnce(result,'<title>FLAREMP — Multiplayer, reimagined</title>','<title>FLAREMP — Private offline preview</title>');
  result=replaceOnce(result,'<section class="build-brief" aria-labelledby="build-brief-title">','<section class="build-brief" aria-labelledby="build-brief-title">\n<p class="offline-preview-note">Private offline preview · saved evidence only. No live services, downloads or game integration.</p>');
  result=replaceOnce(result,'<script src="./site.js" defer></script>','<script type="application/json" id="embedded-status">'+encoded+'</script>\n<script>\n'+script+'\n</script>');
  return result;
}

if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
  try{
    if(process.argv.length!==3||!process.argv[2].endsWith('.html'))throw Error('Usage: node make-preview.mjs /path/to/new-preview.html');
    const output=resolve(process.argv[2]);
    const preview=makePreview({html:read('index.html'),css:Object.fromEntries(styles.map(name=>[name,read(name)])),script:read('site.js'),snapshot:JSON.parse(read('status.json'))});
    writeFileSync(output,preview,{encoding:'utf8',flag:'wx'});
    console.log('Private offline preview written: '+output);
  }catch(error){console.error(error.message);process.exitCode=1;}
}
