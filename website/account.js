// Original browser-local example only. Never authenticates or changes a real account.
export const MAX_ACCOUNTS = 2;
export function example(scenario = 'verified') {
  if (scenario === 'verified') return {scenario, accounts: [1], selected: 1};
  if (scenario === 'unverified') return {scenario, accounts: [1], selected: 1};
  if (scenario === 'suspended') return {scenario, accounts: [1, 2], selected: null};
  throw new Error('Unknown example');
}
export function transition(state, action) {
  if (action.type === 'scenario') return example(action.scenario);
  if (state.scenario === 'suspended') return state;
  if (action.type === 'create' && state.accounts.length < MAX_ACCOUNTS) {
    const slot = [1, 2].find(id => !state.accounts.includes(id));
    if (slot !== undefined) return {...state, accounts: [...state.accounts, slot], selected: slot};
  }
  if (action.type === 'select' && state.accounts.includes(action.slot)) return {...state, selected: action.slot};
  return state;
}
export function description(state) {
  if (state.scenario === 'unverified') return state.accounts.length === MAX_ACCOUNTS ? 'Example: email is unconfirmed; both slots are occupied. A third account cannot be created. Email recovery is unavailable.' : 'Example: email is unconfirmed. A second play account can be created, but email recovery is unavailable.';
  if (state.scenario === 'suspended') return 'Example: both play accounts are blocked by the same platform-wide sanction.';
  if (state.accounts.length === MAX_ACCOUNTS) return 'Example: both slots are occupied. A third account cannot be created.';
  return 'Example: one account exists. A second account can be created in this preview.';
}

if (typeof document !== 'undefined') {
  const slots = document.querySelector('#slots');
  const count = document.querySelector('#account-count');
  const badge = document.querySelector('#identity-state');
  const feedback = document.querySelector('#account-feedback');
  const scenarioButtons = [...document.querySelectorAll('[data-scenario]')];
  let state = example('unverified');
  const element = (tag, cls, text) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.textContent = text;
    return node;
  };
  function render(focusSlot = null) {
    const cards = [];
    count.textContent = `${state.accounts.length} / ${MAX_ACCOUNTS}`;
    const status = state.scenario === 'verified' ? ['green', 'Email confirmed · example'] : state.scenario === 'unverified' ? ['amber', 'Email unconfirmed · example'] : ['red', 'Globally suspended · example'];
    badge.className = `tag ${status[0]}`;
    badge.textContent = status[1];
    for (const button of scenarioButtons) button.setAttribute('aria-pressed', String(button.dataset.scenario === state.scenario));
    for (const id of [1, 2]) {
      const exists = state.accounts.includes(id);
      const selected = state.selected === id;
      const available = state.scenario !== 'suspended';
      const card = element('article', `slot${exists ? '' : ' vacant'}${selected ? ' selected' : ''}`, '');
      const name = element('h3', '', exists ? `Play account 0${id}` : 'Available');
      const detail = element('p', '', state.scenario === 'suspended' ? 'Blocked by a global sanction · example' : exists ? `Example account${selected ? ' · selected' : ''}` : 'One of the two allowed play-account slots.');
      const button = element('button', '', exists ? selected ? 'Selected · example' : available ? 'Select example account' : 'Access blocked' : 'Add example account');
      button.type = 'button';
      button.dataset.slot = String(id);
      button.disabled = !available;
      if (exists) button.setAttribute('aria-pressed', String(selected));
      button.addEventListener('click', () => {
        state = transition(state, exists ? {type: 'select', slot: id} : {type: 'create'});
        render(state.selected);
      });
      card.append(element('span', 'eyebrow', `Slot 0${id}`), name, detail, button);
      cards.push(card);
    }
    slots.replaceChildren(...cards);
    feedback.textContent = description(state) + ' No real account data is stored or sent.';
    if (focusSlot !== null) slots.querySelector(`[data-slot="${focusSlot}"]`)?.focus();
  }
  for (const button of scenarioButtons) button.addEventListener('click', () => {
    state = transition(state, {type: 'scenario', scenario: button.dataset.scenario});
    render();
  });
  render();
}
