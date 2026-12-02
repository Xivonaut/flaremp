import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import {example, transition, description, MAX_ACCOUNTS} from './account.js';

const read = name => readFileSync(new URL(name,import.meta.url),'utf8');
test('one verified identity cannot create a third play account in the demo', () => {
  const initial = example();
  const second = transition(initial,{type:'create'});
  assert.deepEqual(initial.accounts,[1]);
  assert.deepEqual(second.accounts,[1,2]);
  assert.equal(second.selected,2);
  assert.equal(second.accounts.length,MAX_ACCOUNTS);
  assert.equal(transition(second,{type:'create'}),second);
  assert.equal(transition(second,{type:'select',slot:1}).selected,1);
  assert.equal(transition(second,{type:'select',slot:3}),second);
  assert.match(description(second),/third account cannot be created/);
});
test('unverified example keeps two slots but no email recovery; suspension blocks both', () => {
  const unverified=example('unverified');
  assert.deepEqual(unverified.accounts,[1]);
  assert.equal(unverified.selected,1);
  const second=transition(unverified,{type:'create'});
  assert.deepEqual(second.accounts,[1,2]);
  assert.equal(transition(second,{type:'select',slot:1}).selected,1);
  assert.equal(transition(second,{type:'create'}),second);
  assert.match(description(second),/unconfirmed.*third account cannot be created.*Email recovery is unavailable/);
  const suspended=example('suspended');
  assert.equal(suspended.selected,null);
  assert.equal(transition(suspended,{type:'create'}),suspended);
  assert.equal(transition(suspended,{type:'select',slot:1}),suspended);
  assert.match(description(example('suspended')),/both play accounts are blocked/);
  assert.deepEqual(transition(example('suspended'),{type:'scenario',scenario:'verified'}),example());
});
test('account center is reachable and explicitly non-live, with no credential or network path', () => {
  const home=read('index.html'), page=read('account.html'), german=read('account.de.html'), script=read('account.js'), css=read('account.css');
  assert.ok((home.match(/href="\.\/account\.html"/g)||[]).length>=3);
  assert.match(page,/Development preview/);
  assert.match(page,/Sign-in is not open yet/);
  assert.match(page,/MFA is optional; once enabled, it is required at sign-in/);
  assert.match(page,/An unconfirmed email cannot be used for email recovery/);
  assert.match(page,/connect-src 'none'; form-action 'none'/);
  assert.match(page,/noindex,follow/);
  assert.match(page,/aria-live="polite"/);
  assert.match(page,/href="\.\/account\.de\.html"/);
  assert.match(german,/<html lang="de">/);
  assert.match(german,/Die Anmeldung ist noch nicht freigeschaltet/);
  assert.match(german,/href="\.\/account\.html"/);
  assert.match(description(example('unverified'),'de'),/Wiederherstellung per E-Mail ist nicht verfügbar/);
  assert.match(german,/connect-src 'none'; form-action 'none'/);
  assert.doesNotMatch(german,/<form\b|<input\b|type="password"/i);
  assert.doesNotMatch(page,/<form\b|<input\b|type="password"/i);
  assert.doesNotMatch(script,/\bfetch\s*\(|localStorage|sessionStorage|document\.cookie|innerHTML|XMLHttpRequest/);
  assert.match(css,/prefers-reduced-motion:reduce/);
  assert.match(css,/@media\(max-width:720px\)/);
});

test('rendered account controls enforce the illustrative limit and global suspension', () => {
  class Element {
    constructor(tag){this.tag=tag;this.children=[];this.dataset={};this.attributes={};this.listeners={};this.disabled=false;this.textContent='';}
    append(...children){this.children.push(...children);}
    replaceChildren(...children){this.children=children;}
    setAttribute(key,value){this.attributes[key]=value;}
    addEventListener(key,fn){this.listeners[key]=fn;}
    click(){if(!this.disabled)this.listeners.click?.();}
    focus(){this.focused=true;}
    querySelector(selector){const slot=selector.match(/data-slot="(\d)"/)?.[1];return this.children.flatMap(card=>card.children).find(child=>child.dataset.slot===slot);}
  }
  const slots=new Element('div'),count=new Element('strong'),badge=new Element('span'),feedback=new Element('p');
  const buttons=['verified','unverified','suspended'].map(scenario=>{const el=new Element('button');el.dataset.scenario=scenario;return el;});
  const nodes={'#slots':slots,'#account-count':count,'#identity-state':badge,'#account-feedback':feedback};
  const document={documentElement:{lang:'en'},querySelector:s=>nodes[s],querySelectorAll:()=>buttons,createElement:tag=>new Element(tag)};
  runInNewContext(read('account.js').replace(/^export /gm,''),{document});
  assert.equal(count.textContent,'1 / 2');
  slots.querySelector('[data-slot="2"]').click();
  assert.equal(count.textContent,'2 / 2');
  assert.equal(slots.children.length,2);
  assert.equal(slots.querySelector('[data-slot="2"]').textContent,'Selected · example');
  slots.querySelector('[data-slot="1"]').click();
  assert.equal(slots.querySelector('[data-slot="1"]').attributes['aria-pressed'],'true');
  buttons[2].click();
  assert.match(badge.textContent,/Globally suspended/);
  assert.ok(slots.children.every(card=>card.children[3].disabled));
  buttons[1].click();
  assert.equal(count.textContent,'1 / 2');
  assert.ok(slots.children.every(card=>!card.children[3].disabled));
  slots.querySelector('[data-slot="2"]').click();
  assert.equal(count.textContent,'2 / 2');
  assert.match(feedback.textContent,/Email recovery is unavailable/);
  assert.match(feedback.textContent,/No real account data/);
});
