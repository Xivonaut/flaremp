import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

const read=name=>readFileSync(new URL(name,import.meta.url),'utf8');
const styles=['site.css','evidence.css','technology.css','archive.css','showcase.css','scene-motion.css','object-motion/movement-compare.css'];

function replaceOnce(source,needle,replacement){
  const first=source.indexOf(needle);
  if(first<0||source.indexOf(needle,first+needle.length)!==-1)throw Error('Unexpected preview template: '+needle);
  return source.slice(0,first)+replacement+source.slice(first+needle.length);
}

// Bundle only the tracked, original presentation and saved development snapshot.
// Reject raw-text closing tags; JSON is inert and escaped for the HTML parser.
export function makePreview({html,css,script,snapshot,showcaseScript=read('showcase.js'),summaryScript=read('status-summary.js'),sceneMotionScript=read('scene-motion.js'),objectMotionScript=read('object-motion/region-car.js'),peopleMotionScript=read('object-motion/plaza-people.js')}){
  if(!snapshot||!Array.isArray(snapshot.milestones)||typeof snapshot.updated!=='string'||!Number.isFinite(Date.parse(snapshot.updated))||!(/^[a-f0-9]{40}$/).test(snapshot.coreCommit||''))throw Error('Invalid saved snapshot');
  if(typeof script!=='string'||/<\/script/i.test(script))throw Error('Unsafe inline script template');
  let result=html;
  const publicExperience=html.includes('src="./showcase.js"');
  let mainScript=publicExperience?showcaseScript:script;
  const peopleMotion=publicExperience&&html.includes('src="./object-motion/plaza-people.js"');
  if(peopleMotion){if(typeof peopleMotionScript!=='string'||/<\/script/i.test(peopleMotionScript))throw Error('Unsafe inline script template');mainScript=peopleMotionScript+'\n'+mainScript;result=replaceOnce(result,'<script src="./object-motion/plaza-people.js" defer></script>','');}
  const objectMotion=publicExperience&&html.includes('src="./object-motion/region-car.js"');
  if(objectMotion){if(typeof objectMotionScript!=='string'||/<\/script/i.test(objectMotionScript))throw Error('Unsafe inline script template');mainScript=objectMotionScript+'\n'+mainScript;result=replaceOnce(result,'<script src="./object-motion/region-car.js" defer></script>','');}
  const photographicMotion=publicExperience&&html.includes('src="./scene-motion.js"');
  if(photographicMotion){if(typeof sceneMotionScript!=='string'||/<\/script/i.test(sceneMotionScript))throw Error('Unsafe inline script template');mainScript=sceneMotionScript+'\n'+mainScript;result=replaceOnce(result,'<script src="./scene-motion.js" defer></script>','');}
  for(const name of (publicExperience?['showcase.css',...(photographicMotion?['scene-motion.css']:[])]:['site.css','evidence.css','technology.css'])){if(!html.includes('<link rel="stylesheet" href="./'+name+'">'))throw Error('Unexpected preview template: '+name);}
  if(typeof mainScript!=='string'||/<\/script/i.test(mainScript)||typeof summaryScript!=='string'||/<\/script/i.test(summaryScript))throw Error('Unsafe inline script template');
  for(const name of styles){const link='<link rel="stylesheet" href="./'+name+'">';if(!result.includes(link))continue;const content=css[name]??read(name);if(typeof content!=='string'||/<\/style/i.test(content))throw Error('Unsafe inline style template: '+name);result=replaceOnce(result,link,'<style>\n'+content+'\n</style>');}
  const harbor = readFileSync(new URL('./flare-bay-harbor.webp', import.meta.url));
  if(result.includes('url("./flare-bay-harbor.webp")'))result = replaceOnce(result, 'url("./flare-bay-harbor.webp")', 'url("data:image/webp;base64,' + harbor.toString('base64') + '")');
  for(const name of ['harbor-clear.webp','ferry-cutout.webp','flaremp-logo.webp','harbor-poster.webp','waterfront-poster.webp','evening-poster.webp','urban-street-v2.webp','urban-plaza-v2.webp','urban-creator-v2.webp','realistic-servers.webp','urban-aerial-v2.webp','object-motion/coupe-clean-patch.webp','object-motion/plaza-start.webp','object-motion/plaza-arrival.webp','object-motion/plaza-quiet.webp','object-motion/plaza-walk.mp4']){
    if(!result.includes('./'+name)&&!mainScript.includes("'"+name+"'"))continue;
    const data='data:'+(name.endsWith('.mp4')?'video/mp4':'image/webp')+';base64,'+readFileSync(new URL('./'+name,import.meta.url)).toString('base64');
    if(publicExperience)mainScript=mainScript.replaceAll("'"+name+"'",JSON.stringify(data));
    result=result.replaceAll('url("./'+name+'")','url("'+data+'")').replaceAll('src="./'+name+'"','src="'+data+'"').replaceAll('poster="./'+name+'"','poster="'+data+'"').replaceAll('href="./'+name+'"','href="'+data+'"');
  }
  // Portable reviews keep the matching still; the licensed MP4 stays on the website.
  result=result.replace(/<video id="harbor-video"[\s\S]*?<\/video>/,'');
  result=result.replace(/<video data-scene-video[\s\S]*?<\/video>/g,'');
  const encoded=JSON.stringify(snapshot).replace(/</g,'\\u003c').replace(/>/g,'\\u003e').replace(/&/g,'\\u0026');
  if(result.includes('<link rel="icon" type="image/svg+xml" href="./favicon.svg">')){
    const favicon=readFileSync(new URL('./favicon.svg',import.meta.url));
    result=replaceOnce(result,'href="./favicon.svg"','href="data:image/svg+xml;base64,'+favicon.toString('base64')+'"');
  }
  result=result.replace('<meta name="robots" content="index,follow,max-image-preview:large">','<meta name="robots" content="noindex,nofollow">');
  const originalTitle=result.match(/<title>[^<]+<\/title>/)?.[0];
  if(!originalTitle)throw Error('Missing preview title');
  result=replaceOnce(result,originalTitle,'<title>FLAREMP — Private offline preview</title>');
  const note='<p class="offline-preview-note">Private offline preview · saved evidence only. No live services, downloads or game integration.</p>';
  if(result.includes('class="showcase-update"')){
    result=replaceOnce(result,'<p id="showcase-status" aria-live="polite">Public development · release not available.</p>','<p id="showcase-status" aria-live="polite">Public development · release not available.</p>'+note);
    result=result.replaceAll('href="./development.html#progress"','href="#progress"').replaceAll('>Development details<','>Development status<').replaceAll('>Engineering and roadmap archive<','>Development status<').replaceAll('>Explore the development details<','>Development status<');
    result=result.replaceAll('href="./account.html"','href="#access"').replaceAll('>Account<','>Account concept<').replaceAll('>Explore the account center →<','>Account center · website only<');
  }else{
    result=replaceOnce(result,'<section class="build-brief" aria-labelledby="build-brief-title">','<section class="build-brief" aria-labelledby="build-brief-title">\n'+note);
    result=result.replaceAll('href="./index.html"','href="#page-top"').replaceAll('>Return to the FLAREMP experience<','>Back to top<').replaceAll('>Showcase<','>Back to top<');
  }
  result=result.replaceAll('href="./reference-server.html"','href="https://flaremp.net/reference-server.html"').replaceAll('href="./reference-server.de.html"','href="https://reallife.flaremp.net/reference-server.de.html"');
  result=replaceOnce(result,'<script src="./status-summary.js" defer></script>','');
  result=replaceOnce(result,'<script src="./'+(publicExperience?'showcase':'site')+'.js" defer></script>','<script type="application/json" id="embedded-status">'+encoded+'</script>\n<script>\n'+summaryScript+'\n'+mainScript+'\n</script>');
  return result;
}

if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
  try{
    if(![3,4].includes(process.argv.length)||!process.argv[2].endsWith('.html')||(process.argv.length===4&&process.argv[3]!=='--development'))throw Error('Usage: node make-preview.mjs /path/to/new-preview.html [--development]');
    const output=resolve(process.argv[2]);
    const preview=makePreview({html:read(process.argv[3]==='--development'?'development.html':'index.html'),css:Object.fromEntries(styles.map(name=>[name,read(name)])),script:read('site.js'),snapshot:JSON.parse(read('status.json'))});
    writeFileSync(output,preview,{encoding:'utf8',flag:'wx'});
    console.log('Private offline preview written: '+output);
  }catch(error){console.error(error.message);process.exitCode=1;}
}

