/* Planned gameplay belongs to this separate reference server, not the platform. */
(()=>{
  const themes={
    work:{image:'./urban-street-v2.webp',alt:'Original world concept of a coastal city street.',title:'Make a living in your community.',items:['Jobs, qualifications and companies','Trading and a player-driven economy'],summary:'Work & trade · planned for our Reallife server'},
    civic:{image:'./urban-plaza-v2.webp',alt:'Original world concept: groups gather by the waterfront and food truck.',title:'Give the community a say.',items:['Community rules and elections','Public services and a shared budget'],summary:'Town & government · planned for our Reallife server'},
    home:{image:'./urban-aerial-v2.webp',alt:'Original aerial world concept of city blocks and a harbor.',title:'Make a place your own.',items:['Housing and persistent places','Day, weather and an evolving environment'],summary:'Home & weather · planned for our Reallife server'}
  };
  const image=document.querySelector('#reference-image'),state=document.querySelector('#reference-state'),caption=document.querySelector('#reference-caption'),buttons=[...document.querySelectorAll('[data-life]')];
  if(!image||!state||!caption||buttons.length!==3)return;
  function select(key){const t=themes[key];if(!t)return;image.src=t.image;image.alt=t.alt;state.dataset.theme=key;state.innerHTML='<span class="eyebrow">Planned gamemode ideas</span><h3>'+t.title+'</h3><ul>'+t.items.map(item=>'<li>'+item+'</li>').join('')+'</ul>';caption.textContent=t.summary;for(const b of buttons)b.setAttribute('aria-pressed',String(b.dataset.life===key));}
  for(const button of buttons)button.addEventListener('click',()=>select(button.dataset.life));
  select('civic');document.documentElement.classList.add('reference-ready');
})();
