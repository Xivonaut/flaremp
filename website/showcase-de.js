/* Translate newly rendered illustrative state labels without changing their state model. */
(()=>{
  if(document.documentElement.lang!=='de')return;
  const source=document.getElementById('showcase-translations');
  if(!source)return;
  const words=JSON.parse(source.textContent);
  const translate=node=>{
    if(node.nodeType===Node.TEXT_NODE){
      const current=node.textContent,trimmed=current.trim();
      if(Object.hasOwn(words,trimmed))node.textContent=current.replace(trimmed,words[trimmed]);
      return;
    }
    if(node.nodeType!==Node.ELEMENT_NODE)return;
    for(const attr of ['aria-label','alt','data-story-title','data-story-note']){
      const value=node.getAttribute(attr);if(value&&Object.hasOwn(words,value))node.setAttribute(attr,words[value]);
    }
    for(const child of node.childNodes)translate(child);
  };
  translate(document.body);
  const observer=new MutationObserver(records=>{for(const record of records){
    if(record.type==='characterData'||record.type==='attributes')translate(record.target);
    else for(const node of record.addedNodes)translate(node);
  }});
  observer.observe(document.body,{subtree:true,childList:true,characterData:true,attributes:true,attributeFilter:['aria-label','alt','data-story-title','data-story-note']});
})();
