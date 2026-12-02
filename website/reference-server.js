/* Planned gameplay belongs to this separate reference server, not the platform. */
(()=>{
  const german=document.documentElement.lang==='de'||(typeof location!=='undefined'&&/(?:^|[?&])lang=de(?:&|$)/.test(location.search));
  const translations={
    'Skip to content':'Zum Inhalt springen','Server concept':'Serverkonzept','Access':'Zugang','FLAREMP platform':'FLAREMP-Plattform','Reference server navigation':'Referenzserver-Navigation','Choose a planned Reallife theme':'Geplantes Reallife-Thema wählen',
    'Original world concept: groups gather by the waterfront and food truck.':'Originales Weltkonzept: Gruppen am Wasser und beim Foodtruck.',
    'Planned reference server':'Geplanter Referenzserver','Our first server.':'Unser erster Server.',
    'A separate community-server project built on FLAREMP. Its gamemode would define jobs, trade, homes, government and weather.':'Ein eigenständiges Community-Serverprojekt auf Basis von FLAREMP. Sein Gamemode würde Arbeit, Handel, Wohnen, Verwaltung und Wetter gestalten.',
    'FLAREMP supplies the client/server foundation and extension system. Other creators choose their own gamemodes and rules.':'FLAREMP liefert die Client- und Servergrundlage sowie das Erweiterungssystem. Andere Creator wählen ihre eigenen Gamemodes und Regeln.',
    'Built on FLAREMP · planned server · no public access':'Auf FLAREMP aufgebaut · Server geplant · kein öffentlicher Zugang',
    'Our gamemode vision':'Unsere Gamemode-Idee','A community with':'Eine Community mit','its own everyday life.':'eigenem Alltag.',
    'These are ideas for our Reallife server, not fixed rules of the FLAREMP platform.':'Das sind Ideen für unseren Reallife-Server, keine festen Regeln der FLAREMP-Plattform.',
    'Original world concept · not gameplay':'Originales Weltkonzept · kein Gameplay','Work & trade':'Arbeit & Handel','Town & government':'Stadt & Verwaltung','Home & weather':'Wohnen & Wetter',
    'Planned gamemode ideas':'Geplante Gamemode-Ideen','Give the community a say.':'Die Community entscheidet mit.',
    'Community rules and elections':'Gemeinschaftsregeln und Wahlen','Public services and a shared budget':'Öffentliche Dienste und ein gemeinsames Budget',
    'Town & government · planned for our Reallife server':'Stadt & Verwaltung · für unseren Reallife-Server geplant',
    'Read all planned themes':'Alle geplanten Themen lesen',
    'Work & trade covers jobs, qualifications, companies and trading. Town & government covers community rules, elections, services and a budget. Home & weather covers housing, persistent places and a changing environment. All belong to this planned server’s gamemode.':'Arbeit & Handel umfasst Jobs, Qualifikationen, Unternehmen und Handel. Stadt & Verwaltung umfasst Gemeinschaftsregeln, Wahlen, Dienste und ein Budget. Wohnen & Wetter umfasst Wohnungen, dauerhafte Orte und eine veränderliche Umgebung. Alles gehört zum geplanten Gamemode dieses Servers.',
    'Project status':'Projektstatus','No public access yet.':'Noch kein öffentlicher Zugang.',
    'This page presents a planned reference project. A game-server connection address, launch date and playable release are not available.':'Diese Seite zeigt ein geplantes Referenzprojekt. Eine Spielserveradresse, ein Startdatum und eine spielbare Version gibt es noch nicht.',
    'Explore the FLAREMP platform':'FLAREMP-Plattform entdecken','View development status':'Entwicklungsstand ansehen',
    'Independent project. Original world concepts. Reallife is a separate planned server built on FLAREMP.':'Unabhängiges Projekt mit originalen Weltkonzepten. Reallife ist ein eigenständiger geplanter Server auf Basis von FLAREMP.',
    'Public source on GitHub':'Öffentlicher Quellcode auf GitHub'
  };
  if(german){
    document.documentElement.lang='de';
    document.title='Reallife — geplanter FLAREMP-Referenzserver';
    document.querySelector('meta[name="description"]')?.setAttribute('content','Reallife ist unser eigenständiger geplanter Community-Referenzserver auf Basis von FLAREMP. Kein öffentlicher Spielserverzugang.');
    document.querySelector('meta[property="og:title"]')?.setAttribute('content','Reallife — unser geplanter Referenzserver');
    document.querySelector('meta[property="og:description"]')?.setAttribute('content','Eigenständiges Community-Serverprojekt auf Basis von FLAREMP. Geplante Spielkonzepte, kein öffentlicher Zugang.');
    document.querySelector('meta[property="og:image:alt"]')?.setAttribute('content','Originales Weltkonzept einer Community am Wasser.');
    const walker=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);
    while(walker.nextNode()){const node=walker.currentNode,key=node.textContent.trim();if(translations[key])node.textContent=node.textContent.replace(key,translations[key]);}
    for(const node of document.querySelectorAll('[aria-label],[alt]'))for(const attribute of ['aria-label','alt']){const value=node.getAttribute(attribute);if(translations[value])node.setAttribute(attribute,translations[value]);}
  }
  for(const node of document.querySelectorAll('[data-reference-language]')){if(node.dataset.referenceLanguage===(german?'de':'en'))node.setAttribute('aria-current','page');else node.removeAttribute('aria-current');}
  const themes={
    work:{image:'./urban-street-v2.webp',alt:'Original world concept of a coastal city street.',title:'Make a living in your community.',items:['Jobs, qualifications and companies','Trading and a player-driven economy'],summary:'Work & trade · planned for our Reallife server'},
    civic:{image:'./urban-plaza-v2.webp',alt:'Original world concept: groups gather by the waterfront and food truck.',title:'Give the community a say.',items:['Community rules and elections','Public services and a shared budget'],summary:'Town & government · planned for our Reallife server'},
    home:{image:'./urban-aerial-v2.webp',alt:'Original aerial world concept of city blocks and a harbor.',title:'Make a place your own.',items:['Housing and persistent places','Day, weather and an evolving environment'],summary:'Home & weather · planned for our Reallife server'}
  };
  if(german){
    Object.assign(themes.work,{alt:'Originales Weltkonzept einer Küstenstraße.',title:'Gestalte das Arbeitsleben deiner Community.',items:['Jobs, Qualifikationen und Unternehmen','Handel und eine von Spielern gestaltete Wirtschaft'],summary:'Arbeit & Handel · für unseren Reallife-Server geplant'});
    Object.assign(themes.civic,{alt:'Originales Weltkonzept: Gruppen am Wasser und beim Foodtruck.',title:'Die Community entscheidet mit.',items:['Gemeinschaftsregeln und Wahlen','Öffentliche Dienste und ein gemeinsames Budget'],summary:'Stadt & Verwaltung · für unseren Reallife-Server geplant'});
    Object.assign(themes.home,{alt:'Originales Luftbildkonzept von Stadt und Hafen.',title:'Schaffe deinen eigenen Ort.',items:['Wohnraum und dauerhafte Orte','Tageszeit, Wetter und eine veränderliche Umgebung'],summary:'Wohnen & Wetter · für unseren Reallife-Server geplant'});
  }
  const image=document.querySelector('#reference-image'),state=document.querySelector('#reference-state'),caption=document.querySelector('#reference-caption'),buttons=[...document.querySelectorAll('[data-life]')];
  if(!image||!state||!caption||buttons.length!==3)return;
  function select(key){const t=themes[key];if(!t)return;image.src=t.image;image.alt=t.alt;state.dataset.theme=key;state.innerHTML='<span class="eyebrow">'+(german?'Geplante Gamemode-Ideen':'Planned gamemode ideas')+'</span><h3>'+t.title+'</h3><ul>'+t.items.map(item=>'<li>'+item+'</li>').join('')+'</ul>';caption.textContent=t.summary;for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.life===key));}
  for(const button of buttons)button.addEventListener('click',()=>select(button.dataset.life));
  select('civic');document.documentElement.classList.add('reference-ready');
})();
