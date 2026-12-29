/* Clickable mockup of the chosen direction. Plain DOM, no dependencies, works from file://. */
(function () {
  'use strict';
  const VD = window.VD;
  const ic = (n, c) => `<svg class="ic${c ? ' ' + c : ''}" aria-hidden="true" focusable="false"><use href="#i-${n}"/></svg>`;
  const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const STM = {
    running: ['s-running', 'Running', 'running'], stopped: ['s-stopped', 'Stopped', 'stopped'], starting: ['s-busy', 'Starting', 'busy'],
    stopping: ['s-busy', 'Stopping', 'busy'], wait: ['s-wait', 'Waiting for address', 'wait'], unknown: ['s-unknown', 'Unknown', 'unknown'],
    attn: ['s-attn', 'Warning', 'attn'], error: ['s-error', 'Failed', 'error'], offline: ['s-offline', 'Unreachable', 'offline'],
    key: ['s-key', 'Key changed', 'key'], ok: ['s-ok', 'Connected', 'ok'], none: ['s-stopped', 'Not set up', 'stopped'], info: ['info', 'Note', 'stopped'], invalid: ['s-error', 'Settings do not load', 'error'],
    busy: ['s-busy', 'Working', 'busy']
  };
  const st = (k, o) => { o = o || {}; const m = STM[k] || STM.unknown; return `<span class="st ${m[2]}${o.bare ? ' bare' : ''}${o.cls ? ' ' + o.cls : ''}">${ic(m[0])}<span>${o.label || m[1]}</span></span>`; };
  const needs = t => `<span class="needs-l" title="Subyard does not offer this to clients yet">${t}</span>`;
  /* Arrives with Subyard 0.43.0 (contract revision 7): drawn, marked differently. */
  const soon = t => `<span class="needs-l soon" title="Arrives with Subyard 0.43.0, contract revision 7">${t}</span>`;
  /* A mark given as '+text' is of the second kind. */
  const mk = m => m[0] === '+' ? soon(m.slice(1)) : needs(m);
  const mc = m => !m ? '' : m[0] === '+' ? ' needs soon' : ' needs';
  const btn = (label, attrs, cls) => `<button type="button" class="btn${cls ? ' ' + cls : ''}" ${attrs || ''}>${label}</button>`;
  /* A dotted outline around one control that needs Subyard 0.43.0. */
  const nb = h => `<span class="needs soon nb">${h}</span>`;
  const copy = what => btn(ic('copy'), `data-act="toast" data-arg="${what || 'Text'} copied" aria-label="Copy ${(what || 'text').toLowerCase()}"`, 'sm flat icon');

  /* ---------- scenarios ---------- */
  const WEB = 'atlas/web';
  const SHS = (k, o) => Object.assign({}, VD.shared.scenes[k], o);
  const SC = {
    hosts: { page: 'hosts', t: 'Hosts and yards', g: 0 }, large: { page: 'hosts', fleet: 'large', t: 'Many hosts', g: 0 },
    host: { page: 'host', tab: 'overview', t: 'Host', g: 0 }, yard: { page: 'yard', tab: 'overview', t: 'Yard', g: 0 },
    search: { page: 'hosts', overlay: 'palette', q: 'port', t: 'Search', g: 0 },

    journey: { page: 'yard', tab: 'overview', fleet: 'fresh', y: 'local/default', h: 'local', app: { 'local/default': { herdr: 'off', orca: 'off' } }, tools: { 'local/default': { lathe: true, plumb: true, chisel: true } }, t: '“Herdr shows nothing”', g: 1 },
    apps: { page: 'yard', tab: 'apps', t: 'Apps: connected', g: 1 },
    'apps-off': { page: 'yard', tab: 'apps', app: { [WEB]: { herdr: 'off', orca: 'off' } }, t: 'Nothing turned on', g: 1 },
    'apps-working': { page: 'yard', tab: 'apps', app: { [WEB]: { herdr: 'working' } }, work: 'herdr', t: 'Setting up', g: 1 },
    'apps-ready': { page: 'yard', tab: 'apps', app: { [WEB]: { herdr: 'ready', orca: 'missing' } }, t: 'Not connected, app missing', g: 1 },
    'apps-attn': { page: 'yard', tab: 'apps', app: { [WEB]: { herdr: 'linger', orca: 'port', code: 'ext' } }, t: 'Needs attention', g: 1 },
    'apps-attn2': { page: 'yard', tab: 'apps', app: { [WEB]: { herdr: 'oldentry', orca: 'tailscale' } }, t: 'Old entry, no Tailscale', g: 1 },
    'apps-projects': { page: 'yard', tab: 'apps', app: { [WEB]: { herdr: 'projects', orca: 'down' } }, t: 'Projects missing, service down', g: 1 },
    'apps-vm': { page: 'yard', tab: 'apps', y: 'atlas/android', app: { 'atlas/android': { orca: 'elsewhere' } }, t: 'Virtual machine yard', g: 1 },
    'apps-stopped': { page: 'yard', tab: 'apps', ov: { [WEB]: 'stopped' }, t: 'Yard stopped', g: 1 },
    'apps-remote': { page: 'yard', tab: 'apps', fleet: 'laptop', y: 'atlas/default', app: { 'atlas/default': { herdr: 'ready', orca: 'off', code: 'nokey' } }, t: 'Computer without Subyard', g: 1 },
    'apps-orca': { page: 'yard', tab: 'apps', app: { [WEB]: { orca: 'ready' } }, overlay: 'orcapair', appId: 'orca', t: 'Pair Orca', g: 1 },

    'first-run': { page: 'setup', fleet: 'empty', fr: 'where', t: 'Where', g: 2 },
    'fr-install': { page: 'setup', fleet: 'empty', fr: 'install', t: 'Install', g: 2 },
    'fr-check': { page: 'setup', fleet: 'empty', fr: 'check', t: 'Check', g: 2 },
    'fr-check-fail': { page: 'setup', fleet: 'empty', fr: 'checkfail', t: 'Check failed', g: 2 },
    'fr-create': { page: 'setup', fleet: 'empty', fr: 'create', t: 'Create', g: 2 },
    'fr-password': { page: 'setup', fleet: 'empty', fr: 'create', overlay: 'sudo', plan: 'firstyard', t: 'Password', g: 2 },
    'fr-restart': { page: 'setup', fleet: 'empty', fr: 'restart', t: 'Restart', g: 2 },
    'fr-connect': { page: 'setup', fleet: 'empty', fr: 'connecting', t: 'Connecting', g: 2 },
    'fr-done': { page: 'setup', fleet: 'empty', fr: 'done', t: '“Your yard is in Herdr”', g: 2 },
    'fr-server': { page: 'setup', fleet: 'empty', fr: 'server', frPath: 'server', t: 'Server: address', g: 2 },
    'fr-server-nokey': { page: 'setup', fleet: 'empty', fr: 'skeygen', frPath: 'server', t: 'Server: create a key', g: 2 },
    'fr-server-key': { page: 'setup', fleet: 'empty', fr: 'skey', frPath: 'server', t: 'Server: key', g: 2 },
    'fr-server-install': { page: 'setup', fleet: 'empty', fr: 'sinstall', frPath: 'server', t: 'Server: install', g: 2 },
    'fr-server-password': { page: 'setup', fleet: 'empty', fr: 'create', frPath: 'server', srvpw: true, overlay: 'sudo', plan: 'firstyard', t: 'Server: password', g: 2 },

    settings: { page: 'yard', tab: 'settings', t: 'Yard settings', g: 3 },
    'setting-edit': { page: 'yard', tab: 'settings', overlay: 'setting', set: 'SSH_PORT', t: 'Edit a setting', g: 3 },
    'setting-file': { page: 'yard', tab: 'settings', overlay: 'setting', set: 'agents/lathe/settings.json', sf: 'all', t: 'File setting: cannot do this yet', g: 3 },
    'host-settings': { page: 'host', tab: 'settings', t: 'Host settings', g: 3 },
    envs: { page: 'yard', tab: 'envs', t: 'Environments', g: 3 },
    'add-project': { page: 'yard', tab: 'overview', overlay: 'addproject', t: 'Add project', g: 3 },
    repo: { page: 'host', tab: 'repo', t: 'Repository', g: 3 },
    'repo-connect': { page: 'host', tab: 'repo', h: 'local', overlay: 'repoconnect', t: 'Connect repository', g: 3 },
    'repo-diverged': { page: 'host', tab: 'repo', repo: 'diverged', t: 'Settings differ', g: 3 },
    trust: { page: 'host', tab: 'trust', t: 'Keys and secrets', g: 3 },
    secret: { page: 'host', tab: 'trust', overlay: 'secret', sec: { name: 'npm-token', kind: 'value' }, t: 'Secret entry', g: 3 },
    github: { page: 'host', tab: 'trust', overlay: 'github', t: 'GitHub connection', g: 3 },
    'trust-revoke': { page: 'host', tab: 'trust', overlay: 'plan', plan: 'untrust', t: 'Revoke trust', g: 3 },
    'subyard-add': { page: 'host', tab: 'trust', overlay: 'plan', plan: 'regadd', t: 'Add a server to the list', g: 3 },
    network: { page: 'host', tab: 'network', t: 'Network', g: 3 },
    'yard-invalid': { page: 'yard', tab: 'overview', y: 'atlas/android', ov: { 'atlas/android': 'invalid' }, t: 'Settings do not load', g: 3 },

    'op-plan': { page: 'yard', tab: 'overview', overlay: 'plan', plan: 'stop', t: 'Review plan', g: 4 },
    'op-password': { page: 'host', tab: 'overview', fleet: 'fresh', y: 'local/default', h: 'local', app: { 'local/default': { herdr: 'off', orca: 'off' } }, overlay: 'sudo', plan: 'update', t: 'Administrator password', g: 4 },
    'op-password-wrong': { page: 'host', tab: 'overview', fleet: 'fresh', y: 'local/default', h: 'local', app: { 'local/default': { herdr: 'off', orca: 'off' } }, overlay: 'sudo', plan: 'update', pwErr: 'bad', t: 'Password not accepted', g: 4 },
    'op-run': { page: 'yard', tab: 'overview', op: 'run', ov: { [WEB]: 'stopping' }, t: 'Progress', g: 4 },
    'op-fail': { page: 'yard', tab: 'overview', op: 'fail', overlay: 'opfail', t: 'Failure', g: 4 },
    'op-unknown': { page: 'yard', tab: 'overview', op: 'unknown', overlay: 'opunknown', ov: { [WEB]: 'unknown' }, t: 'Unknown outcome', g: 4 },

    connect: { page: 'connect', step: 1, t: 'Connect: address', g: 5 },
    'connect-nokey': { page: 'connect', step: 1, nokey: true, t: 'Connect: no key yet', g: 5 },
    'connect-key': { page: 'connect', step: 2, t: 'Connect: server key', g: 5 },
    'connect-done': { page: 'connect', step: 3, fleet: 'plus', t: 'Connect: checks', g: 5 },
    'connect-nosubyard': { page: 'connect', step: 3, cvar: 'nosub', t: 'Connect: no Subyard', g: 5 },
    'connect-old': { page: 'connect', step: 3, cvar: 'old', t: 'Connect: Subyard too old', g: 5 },
    install: { page: 'connect', step: 3, cvar: 'nosub', overlay: 'install', inst: { mode: 'install', phase: 'ask' }, t: 'Install Subyard', g: 5 },
    'no-subyard': { page: 'host', tab: 'overview', fleet: 'laptop', h: 'local', t: 'This computer without Subyard', g: 5 },
    'err-key': { page: 'errkey', h: 'forge', t: 'Changed server key', g: 5 },
    'err-unreachable': { page: 'host', tab: 'overview', fleet: 'atlasdown', h: 'atlas', t: 'Unreachable host', g: 5 },
    'err-missing': { page: 'errmissing', t: 'Yard missing', g: 5 },

    /* shared settings across hosts: the journey of one setting first, then the cases around it */
    'sh-overview': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair'), t: 'Overview: differs', g: 6 },
    'sh-setting': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { view: 'setting' }), t: 'One setting', g: 6 },
    'sh-make': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { view: 'setting' }), overlay: 'shmake', t: 'Value and hosts', g: 6 },
    'sh-review': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { view: 'setting' }), overlay: 'shreview', t: 'One review', g: 6 },
    'sh-run': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { auto: 'run' }), t: 'Host by host', g: 6 },
    'sh-done': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { auto: 'done' }), t: 'Same everywhere', g: 6 },
    'sh-some': { page: 'shared', tab: 'settings', fleet: 'trio', sh: SHS('some', { view: 'setting', pick: { on: { quarry: false } } }), overlay: 'shmake', t: 'Only some hosts', g: 6 },
    'sh-some-review': { page: 'shared', tab: 'settings', fleet: 'trio', sh: SHS('some', { view: 'setting', pick: { on: { quarry: false } } }), overlay: 'shreview', t: 'Only some hosts: review', g: 6 },
    'sh-some-run': { page: 'shared', tab: 'settings', fleet: 'trio', sh: SHS('some', { auto: 'run', pick: { on: { quarry: false } } }), t: 'Only some hosts: steps', g: 6 },
    'sh-override': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('override', { view: 'setting' }), t: 'A value in the way', g: 6 },
    'sh-offline': { page: 'shared', tab: 'settings', fleet: 'quad', sh: SHS('offline'), t: 'Offline host', g: 6 },
    'sh-offline-review': { page: 'shared', tab: 'settings', fleet: 'quad', sh: SHS('offline', { view: 'setting' }), overlay: 'shreview', t: 'Offline host: review', g: 6 },
    'sh-partial': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { auto: 'partial' }), t: 'Partial result', g: 6 },
    'sh-continue': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('pair', { auto: 'cont' }), t: 'Continue later', g: 6 },
    'sh-first': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('first'), t: 'First setup', g: 6 },
    'sh-first-setup': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('first'), overlay: 'shsetup', t: 'First setup: assistant', g: 6 },
    'sh-one': { page: 'shared', tab: 'hosts', fleet: 'pair', sh: SHS('one'), t: 'Only one host has it', g: 6 },
    'sh-join': { page: 'shared', tab: 'hosts', fleet: 'trio', sh: SHS('join'), overlay: 'shjoin', t: 'Host with its own values joins', g: 6 },
    'sh-changed': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('changed'), t: 'Changed later on one host', g: 6 },
    'sh-stop': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('same', { view: 'setting' }), overlay: 'shstop', t: 'Stop sharing', g: 6 },
    'sh-stop-review': { page: 'shared', tab: 'settings', fleet: 'pair', sh: SHS('same', { view: 'setting', pick: { mode: 'stop' } }), overlay: 'shreview', t: 'Stop sharing: review', g: 6 },
    'sh-many': { page: 'shared', tab: 'settings', fleet: 'ten', sh: SHS('many'), t: 'Ten hosts', g: 6 },
    'sh-hosts': { page: 'shared', tab: 'hosts', fleet: 'ten', sh: SHS('many'), t: 'Hosts of the shared settings', g: 6 }
  };
  const GROUPS = ['Hosts and yards', 'Apps', 'First run', 'Configuration', 'Operation', 'Connection and failures', 'Shared settings'];
  const HOST_TABS = [['overview', 'Overview', 'host'], ['settings', 'Settings', 'sliders'], ['repo', 'Repository', 'git'], ['trust', 'Keys and secrets', 'key', 'Keys'], ['network', 'Network', 'network']];
  const YARD_TABS = [['overview', 'Overview', 'yard'], ['apps', 'Apps', 'apps'], ['settings', 'Settings', 'sliders'], ['envs', 'Environments', 'layers']];
  /* adv: "Show advanced details", off by default. Everything an expert needs stays reachable behind it. */
  const V = { theme: 'light', width: 'wide', accent: 'system', marks: true, adv: false };
  const src = t => V.adv ? `<span class="src" title="Where the check comes from">${t}</span>` : '';
  const BASE = () => ({ id: 'hosts', page: 'hosts', tab: 'overview', fleet: 'normal', y: WEB, h: 'atlas', overlay: null, plan: null, op: null, step: 1, set: 'SSH_PORT', repo: '', q: '', pi: 0, sf: 'changed', sq: '', hf: 'all', pop: null, toast: null, pane: 'content', rg: 'quarry', regAdded: false, collapsed: {}, ov: {}, draft: null, cerr: false, repair: false, cancel: false, dest: 'dev@quarry.example', newval: null,
    app: {}, tools: {}, kauth: {}, srvpw: false, checked: false, added: {}, open: {}, appId: 'herdr', after: null, appMsg: '', sub: false,
    fr: 'where', frPath: 'local', frApps: { herdr: true }, frTools: { lathe: true, plumb: true, chisel: true }, keymade: false, nokey: false, cvar: '', inst: null, pwErr: '', sec: null, ap: 'git', gh: {}, ghOn: {}, orca: '', opTitle: '', opPlan: '', sh: null });
  let S = BASE();
  let root, timer = null, toastTimer = null;

  /* Things that finish by themselves (an operation, a step of the assistant). A scene opened from the
     page's buttons holds them, so that the state can be looked at; flush() lets them happen. */
  let pend = [], holding = false;
  function later(fn, ms) { const e = { fn, t: 0 }; pend.push(e); if (!holding) e.t = setTimeout(() => { pend = pend.filter(x => x !== e); fn(); }, ms || 1600); }
  function flush() { let n = 0; while (pend.length && n++ < 12) { const e = pend.shift(); clearTimeout(e.t); e.fn(); } }
  function dropPending() { pend.forEach(e => clearTimeout(e.t)); pend = []; }

  const hosts = () => VD.fleets[S.fleet] || VD.fleets.normal;
  const findHost = id => hosts().find(h => h.id === id) || VD.fleets.large.find(h => h.id === id) || VD.fleets.normal[1];
  function findYard(key) {
    const [hid, yn] = key.split('/'); const h = findHost(hid); const y = h.yards.find(v => v.name === yn);
    return y ? { h, y, key } : { h: VD.fleets.normal[1], y: VD.fleets.normal[1].yards[1], key: WEB };
  }
  const ystate = (h, y) => S.ov[h.id + '/' + y.name] || y.state;
  const plural = (n, w) => n + ' ' + w + (n === 1 ? '' : 's');
  const hicon = h => h.id === 'local' ? 'computer' : 'host';
  /* Does this computer have Subyard of its own? Without it an app here needs another way into a server's yard. */
  const hasHere = () => hosts().some(h => h.id === 'local' && h.status !== 'none');
  const placeOf = h => h.id === 'local' ? 'this computer' : h.label;
  const projectsOf = f => f.y.projects.concat(S.added[f.key] || []);

  /* State that belongs to a host: each entry names its section. */
  function repoState(h) { if (S.sh && S.sh.none) return S.sh.none.includes(h.id) ? 'none' : 'ok'; return h.id === 'local' || h.fresh ? 'none' : h.id === 'atlas' ? (S.repo === 'diverged' ? 'diverged' : S.repo === 'aside' ? 'ok' : 'behind') : 'ok'; }
  function hostMarks(h) {
    if (h.status !== 'ok') return [];
    const m = []; const r = repoState(h);
    if (r === 'behind') m.push({ tab: 'repo', s: 'attn', t: 'Shared settings: 2 changes waiting', src: 'host.sync.status' });
    if (r === 'diverged') m.push({ tab: 'repo', s: 'error', t: 'Shared settings: differ from the shared copy', src: 'host.sync.status' });
    if (h.id === 'atlas') m.push({ tab: 'trust', s: 'attn', t: 'Secrets: 1 conflict', src: 'credential.status' });
    return m;
  }
  /* Sections of a host that have nothing in them stay out of the way until they are needed. */
  function hostTabs(h) {
    return HOST_TABS.filter(t => V.adv || S.tab === t[0] || !(t[0] === 'repo' && repoState(h) === 'none' && h.fresh) && !(t[0] === 'trust' && h.fresh && h.id === 'local') && !(t[0] === 'network' && h.yards.length < 2));
  }
  /* The object whose settings are shown: the selected yard, or the selected host. */
  function scope() {
    if (S.page === 'yard') { const f = findYard(S.y); return { yard: true, h: f.h, y: f.y, name: 'yard ' + f.y.name, label: f.h.label + ' › ' + f.y.name, cli: (f.h.id === 'local' ? '' : f.h.hostId + '/') + f.y.name }; }
    const h = findHost(S.h); return { yard: false, h, y: null, name: h.label, label: h.label, cli: h.id === 'local' ? '' : h.hostId + '/default' };
  }
  function curSettings() {
    if (scope().yard) return S.ov[S.y] === 'invalid' ? VD.settings.map(s => s.n === 'LIMITS_MEMORY' ? Object.assign({}, s, { v: '12 GB', src: 'yard', store: 'local', bad: 'Not a size. Use a number with a unit, for example 12GiB.', layers: null }) : s) : VD.settings;
    return VD.settings.filter(s => s.scopes.includes('host') || s.scopes.includes('shared')).map(s => s.n === 'SSH_PORT' ? Object.assign({}, s, { v: '2230', src: 'host', store: 'Git', layers: null }) : s.src === 'yard' ? Object.assign({}, s, { v: s.d || 'unset', src: 'default', store: '' }) : s);
  }

  /* ---------- small shared parts ---------- */
  const isOpen = (id, def) => id in S.open ? S.open[id] : !!def;
  /* A collapsed block: "Details", "6 checks passed". Expert data sits in these, one click further. */
  function disc(id, label, body, def, cls) {
    const o = isOpen(id, def);
    return `<div class="disc${cls ? ' ' + cls : ''}"><button type="button" class="discb" data-act="disc" data-arg="${id}" data-def="${def ? 1 : 0}" aria-expanded="${o}" data-k="dc-${id}">${ic(o ? 'down' : 'next')}<span>${label}</span></button>${o ? `<div class="discbody">${body}</div>` : ''}</div>`;
  }
  /* "Cannot do this yet": stands wherever Veranda has no way to do it. Never a command to copy. */
  function cannot(sentence, o) {
    o = o || {};
    return `<div class="n7">${ic('lock')}<span class="rt"><b class="wrap2">${sentence}</b>${o.newer === false ? '' : `<small>Needs a newer Subyard.${o.mark ? ' ' + mk(o.mark) : ''}</small>`}${o.more ? `<small>${o.more}</small>` : ''}${V.adv && o.cmd ? `<small>Advanced: <span class="mono">${esc(o.cmd)}</span></small>` : ''}</span><span class="rs">${btn('Save report', 'data-act="report"', 'sm flat')}</span></div>`;
  }
  const support = (id, text, advText) => disc(id, 'Details for support', `<p class="cap">${text}${V.adv && advText ? ' · ' + advText : ''}</p>`, false, 'center');
  const sw = (on, label, attrs, dis) => `<button type="button" class="sw-t" role="switch" aria-checked="${!!on}" aria-label="${label}" ${attrs || ''}${dis ? ' disabled' : ''}></button>`;
  const lines = rows => `<div class="blist">${rows.map(r => `<div class="brow compact">${r[0] === 'wait' ? st('stopped', { bare: true, label: 'Waiting' }) : st(r[0], { bare: true, label: r[0] === 'ok' ? 'Done' : r[0] === 'busy' ? 'In progress' : '' })}<span class="rt"><b class="wrap2${r[0] === 'wait' ? ' dim' : ''}">${r[1]}</b>${r[2] ? `<small>${r[2]}</small>` : ''}</span>${r[3] ? `<span class="rs">${r[3]}</span>` : ''}</div>`).join('')}</div>`;

  /* ---------- sidebar ---------- */
  function side() {
    const head = `<div class="hb">
      ${btn(ic('search'), 'data-act="palette" aria-label="Search (Ctrl+K)" title="Search (Ctrl+K)" data-k="sb-search"', 'flat icon')}
      <div class="hb-title"><span>Veranda</span></div>
      ${btn(ic('menu'), 'data-act="pop" data-arg="menu" aria-label="Main menu" aria-haspopup="menu" data-k="sb-menu"', 'flat icon')}
    </div>`;
    return `<aside class="side" aria-label="Navigator">${head}${sideTree(true)}</aside>`;
  }
  function sideTree(withAll) {
    const hs = hosts(); const many = hs.length > 4;
    let rows = '';
    if (withAll) rows += `<button type="button" class="srow" data-nav="hosts" data-k="s-hosts"${S.page === 'hosts' ? ' aria-current="page"' : ''}>${ic('grid')}<span class="lbl">Hosts and yards</span></button>`;
    /* Spans hosts, so it sits beside "Hosts and yards", above the hosts. Out of the way while there is one host. */
    if (withAll && (hs.filter(h => h.status !== 'none').length > 1 || S.page === 'shared')) rows += `<button type="button" class="srow" data-act="shopen" data-k="s-shared"${S.page === 'shared' ? ' aria-current="page"' : ''}>${ic('layers')}<span class="lbl">Shared settings</span>${S.sh && SHD.rows.some(n => shVerdict(n).tone === 'attn') ? st('attn', { bare: true, label: 'A shared setting needs attention' }) : ''}</button>`;
    for (const h of hs) {
      const open = !S.collapsed[h.id]; const marks = hostMarks(h);
      const cur = (S.page === 'host' || S.page === 'errkey') && S.h === h.id;
      rows += `<div class="hrow">${h.yards.length ? `<button type="button" class="btn flat icon sm" data-act="collapse" data-arg="${h.id}" aria-expanded="${open}" aria-label="${open ? 'Collapse' : 'Expand'} ${h.label}" data-k="c-${h.id}">${ic(open ? 'down' : 'next')}</button>` : '<span class="hpad"></span>'}
        <button type="button" class="srow host" data-host="${h.id}" data-k="h-${h.id}"${cur ? ' aria-current="page"' : ''}>${ic(hicon(h))}<span class="lbl">${h.label}</span>${h.status !== 'ok' ? st(h.status, { bare: true }) : marks.length ? st(marks.some(m => m.s === 'error') ? 'error' : 'attn', { bare: true, label: marks.map(m => m.t).join('; ') }) : (!open ? `<span class="hint">${h.yards.length}</span>` : '')}</button></div>`;
      if (open) for (const y of h.yards) {
        const key = h.id + '/' + y.name; const cur2 = S.page === 'yard' && S.y === key;
        rows += `<button type="button" class="srow yard" data-yard="${key}" data-k="y-${key}"${cur2 ? ' aria-current="page"' : ''}>${st(h.status === 'offline' ? 'unknown' : ystate(h, y), { bare: true, label: h.status === 'offline' ? 'Last seen ' + STM[y.state][1] : '' })}<span class="lbl${h.status === 'offline' ? ' dim' : ''}">${y.name}</span>${y.findings ? st('attn', { bare: true, label: plural(y.findings, 'problem') }) : ''}</button>`;
      }
    }
    return `${many ? `<div class="sfilter"><label class="entry">${ic('search')}<span class="sr">Filter yards</span><input type="text" placeholder="Filter yards" data-k="s-filter" id="s-filter"></label></div>` : ''}
      <div class="scroll"><nav class="slist" aria-label="Hosts and yards">${rows}</nav></div>
      <div class="sfoot">${btn(ic('plus') + ' Connect a server', `data-nav="connect" data-k="s-connect"${S.page === 'connect' ? ' aria-current="page"' : ''}`, 'flat')}</div>`;
  }

  /* ---------- shared row builders ---------- */
  function yardRow(h, y, compact) {
    const key = h.id + '/' + y.name; const off = h.status === 'offline'; const s = ystate(h, y);
    const sub = [off ? 'Last seen ' + STM[y.state][1].toLowerCase() : STM[s][1], y.kind === 'vm' ? 'virtual machine' : y.kind, plural(y.projects.length + (S.added[key] || []).length, 'project')].join(' · ');
    let acts = '';
    if (y.findings) acts += `<span class="tag warn">${ic('s-attn')}${plural(y.findings, 'problem')}</span>`;
    if (!off) {
      if (s === 'running') acts += btn(ic('power'), `data-act="stop" data-arg="${key}" aria-label="Stop ${y.name}…" title="Stop…"`, 'sm flat icon wide-only');
      else if (s === 'stopped') acts += btn('Start', `data-act="start" data-arg="${key}" aria-label="Start ${y.name}"`, 'sm wide-only');
    }
    return `<div class="brow${compact ? ' compact' : ''}"><button type="button" class="rowmain" data-yard="${key}" data-k="r-${key}">${st(off ? 'unknown' : s, { bare: true })}<span class="rt"><b>${y.name}</b><small>${sub}</small></span></button><span class="rs">${acts}${ic('next', 'dim narrow-only')}</span></div>`;
  }
  function hostStatusLine(h) {
    if (h.status === 'ok') return `${st('ok')}<span class="cap">Subyard ${h.engine}</span>`;
    if (h.status === 'offline') return `${st('offline')}<span class="cap">last answered ${h.seen}</span>`;
    if (h.status === 'key') return st('key');
    return st('none');
  }
  /* One check: state and what it says. With attrs the row opens the section it belongs to.
     The name of the source is an expert detail; a mark says which release brings the data. */
  function chk(state, title, detail, source, attrs, mark, extra) {
    const tail = (mark ? mk(typeof mark === 'string' ? mark : source) : src(source)) + (extra || '');
    const inner = `${st(state, { bare: true, label: state === 'ok' ? 'Passed' : '' })}<span class="rt"><b class="wrap2">${title}</b><small>${detail}</small></span><span class="rs">${tail}${attrs ? ic('next', 'dim') : ''}</span>`;
    const cls = mc(typeof mark === 'string' ? mark : mark ? 'x' : '') + (tail ? '' : ' solo');
    return attrs ? `<button type="button" class="brow wrapn chk${cls}" ${attrs}>${inner}</button>` : `<div class="brow wrapn chk${cls}">${inner}</div>`;
  }

  /* ---------- pages ---------- */
  const P = {};
  P.hosts = function () {
    const hs = hosts(); const all = [];
    hs.forEach(h => h.yards.forEach(y => all.push({ h, y })));
    const running = all.filter(a => a.h.status === 'ok' && ystate(a.h, a.y) === 'running').length;
    const stopped = all.filter(a => ystate(a.h, a.y) === 'stopped').length;
    const large = all.length > 12;
    const hf = S.hf;
    const match = a => hf === 'all' || (hf === 'findings' && a.y.findings) || (hf === 'running' && a.h.status === 'ok' && ystate(a.h, a.y) === 'running') || (hf === 'stopped' && ystate(a.h, a.y) === 'stopped');
    const chip = (id, label, n) => `<button type="button" class="chip" data-act="hf" data-arg="${id}" aria-pressed="${hf === id}" data-k="hf-${id}">${label} <b>${n}</b></button>`;
    let groups = '';
    for (const h of hs) {
      const ys = h.yards.filter(y => match({ h, y }));
      if (hf !== 'all' && !ys.length) continue;
      const marks = hostMarks(h);
      let body;
      if (h.status === 'key') { if (hf !== 'all') continue; body = `<div class="brow wrapn">${st('key', { bare: true })}<span class="rt"><b class="wrap2">Yards are hidden until the server’s key is reviewed.</b><small>The key this server shows differs from the one you confirmed.</small></span><span class="rs">${src('connection store')}${btn('Review key', 'data-nav="err-key"', 'sm')}</span></div>`; }
      else if (h.status === 'none') { if (hf !== 'all') continue; body = `<div class="brow wrapn">${ic('computer')}<span class="rt"><b class="wrap2">Subyard is not on this computer.</b><small>Yards can run here too.</small></span><span class="rs">${btn('Set up…', 'data-act="setup" data-arg="install" data-k="hs-setup"', 'sm')}</span></div>`; }
      else body = (marks.length && hf === 'all' ? `<div class="brow compact hmarks">${marks.map(m => `<button type="button" class="btn sm flat" data-host="${h.id}" data-tab="${m.tab}" data-k="mk-${h.id}-${m.tab}"${V.adv ? ` title="${m.src}"` : ''}>${st(m.s, { bare: true })}${m.t}</button>`).join('')}</div>` : '') + (ys.map(y => yardRow(h, y, large)).join('') || `<div class="brow"><span class="rt"><small>No yards on this host.</small></span></div>`);
      groups += `<section class="group"><div class="ghead"><h2><button type="button" class="btn flat sm hostbtn" data-host="${h.id}" data-k="g-${h.id}">${ic(hicon(h))} ${h.label}</button>${hostStatusLine(h)}</h2></div><div class="blist">${body}</div></section>`;
    }
    return {
      title: 'Hosts and yards', sub: '',
      body: `<div class="phead"><h1 tabindex="-1">Hosts and yards</h1><div class="meta"><span>${plural(hs.length, 'host')}</span><span>${plural(all.length, 'yard')}</span><span>${running} running</span><span>${stopped} stopped</span></div></div>
      ${large ? `<div class="chips" role="group" aria-label="Filter yards by state">${chip('all', 'All', all.length)}${chip('running', 'Running', running)}${chip('stopped', 'Stopped', stopped)}${chip('findings', 'With problems', all.filter(a => a.y.findings).length)}</div>` : ''}
      ${groups}
      <div class="blist"><button type="button" class="brow" data-nav="connect" data-k="hs-connect">${ic('plus')}<span class="rt"><b>Connect a server…</b></span></button></div>`
    };
  };

  /* ---------- apps: what opens this yard ---------- */
  const appById = id => VD.apps.find(a => a.id === id) || VD.apps[0];
  function appRaw(key, id) { const o = S.app[key] || {}; if (id in o) return o[id]; const d = VD.appDefaults[key] || {}; return id in d ? d[id] : (id === 'code' ? 'ok' : 'off'); }
  function setApp(key, id, state) { S.app = Object.assign({}, S.app, { [key]: Object.assign({}, S.app[key], { [id]: state }) }); }
  function appState(f, id) {
    const s = ystate(f.h, f.y);
    if (id === 'herdr' && f.y.kind === 'vm') return 'na';
    if (s === 'starting' || s === 'wait') return 'starting';
    if (s !== 'running') return 'stopped';
    return appRaw(f.key, id);
  }
  const LINKED = ['connected', 'linger', 'oldentry', 'projects', 'down'];
  const ATTN = ['linger', 'oldentry', 'projects', 'down', 'port', 'tailscale', 'ext', 'nokey'];
  const keyAllowed = f => hasHere() || (f.key in S.kauth ? S.kauth[f.key] : LINKED.includes(appRaw(f.key, 'herdr')));
  const machineName = f => f.h.hostId + '-' + f.y.name;
  function toolsOf(key) { const o = S.tools[key] || {}; return VD.tools.map(t => Object.assign({}, t, { on: t.id in o ? o[t.id] : t.on })); }

  /* The check list of one app: the same four groups in the same order for every app.
     Each entry: group, state, name of the check, cause when it fails, fix button, mark. */
  /* "Ready, not connected yet" is a step the user has not taken, not a problem: the row offers Connect and the list stays clean. */
  function appChecks(f, a, s) {
    const N = a.name, id = a.id, key = f.key; const srv = f.h.id === 'local' ? 'This computer' : 'The server';
    const fix = (label, attrs, cls) => btn(label, attrs + ` data-k="fx-${id}-${label.replace(/\W+/g, '')}"`, 'sm' + (cls ? ' ' + cls : ''));
    const plan = (label, kind) => fix(label, `data-act="appplan" data-arg="${id}|${kind}"`);
    /* own: a check Veranda makes itself on this computer; it is listed also when it passes. */
    const out = []; const add = (g, state, title, cause, b, mark, own) => out.push({ g, state, title, cause: cause || '', b: b || '', mark: mark || '', own: !!own });
    const stopped = s === 'stopped' || s === 'starting', off = s === 'off', gone = s === 'missing' || s === 'elsewhere';
    const yardOk = !stopped;
    const svcOk = yardOk && !off && s !== 'working' && s !== 'down';
    /* This computer */
    add('This computer', gone ? 'fail' : 'ok', `${N} is installed`, gone ? `${N} is not installed on this computer.` : '', gone ? fix('Get ' + N, `data-act="getapp" data-arg="${id}"`) : '', '', true);
    if (id === 'orca') add('This computer', gone ? 'skip' : 'ok', 'Tailscale is running on this computer', '', '', '', true);
    if (id === 'code') add('This computer', s === 'ext' ? 'fail' : gone ? 'skip' : 'ok', 'Remote - SSH extension is present', s === 'ext' ? 'VS Code needs its Remote - SSH extension.' : '', s === 'ext' ? fix('Install extension', 'data-act="installext"') : '', '', true);
    /* Yard */
    add('Yard', stopped ? 'fail' : 'ok', 'Yard is running', stopped ? (s === 'starting' ? 'The yard is starting.' : 'The yard is stopped.') : '', s === 'stopped' ? fix('Start yard', `data-act="start" data-arg="${key}"`) : '');
    if (id !== 'code') {
      add('Yard', !yardOk ? 'skip' : off ? 'fail' : 'ok', `${N} is turned on`, off ? `${N} is not turned on in this yard. Use the switch above.` : '');
      add('Yard', !yardOk || off ? 'skip' : s === 'working' ? 'busy' : s === 'down' ? 'fail' : 'ok', `${N} is running`, s === 'down' ? `${N} is turned on but not running.` : s === 'working' ? 'Being set up now.' : '', s === 'down' ? plan('Start ' + N, 'startsvc') : '');
      add('Yard', !svcOk ? 'skip' : s === 'linger' ? 'fail' : 'ok', `${N} stays running and is up to date`, s === 'linger' ? `${N} stops when nobody is logged in to the yard.` : '', s === 'linger' ? plan('Repair', 'repair') : '');
    }
    /* Route */
    if (id === 'orca') {
      /* Orca connects through Tailscale only. Neither failure has a button: Veranda cannot fix them. */
      const where = f.h.id === 'local' ? 'this computer' : f.h.label;
      if (f.h.id !== 'local' || s === 'tailscale') add('Route', !svcOk ? 'skip' : s === 'tailscale' ? 'fail' : 'ok', `${srv} is on Tailscale`, s === 'tailscale' ? `Orca connects only through Tailscale, and ${where} is not on it.` : '');
      add('Route', !svcOk || s === 'tailscale' || gone ? 'skip' : s === 'port' ? 'fail' : 'ok', `This computer reaches Orca’s port ${a.port} through Tailscale`, s === 'port' ? `Orca connects only through Tailscale, and its rules do not let this computer reach port ${a.port} of ${where}.` : '', '', '', true);
    } else {
      if (!hasHere()) { const aOk = keyAllowed(f); add('Route', !yardOk || gone ? 'skip' : aOk ? 'ok' : 'fail', 'The yard accepts this computer’s key', aOk ? '' : 'The yard does not know this computer’s key.', yardOk && !gone && !aOk ? fix('Allow this computer…', `data-act="allowkey" data-arg="${id}"`) : '', '+key grant: 0.43.0'); }
      else if (id === 'code') add('Route', yardOk ? 'ok' : 'skip', 'This computer knows the yard’s address');
    }
    /* In the app */
    if (id === 'herdr') {
      const reg = LINKED.includes(s) && s !== 'oldentry';
      add('In the app', !svcOk || gone || s === 'ready' ? 'skip' : reg ? 'ok' : 'fail', 'Herdr on this computer lists this yard', s === 'oldentry' ? 'Herdr lists an older copy of this yard.' : reg ? '' : 'Herdr on this computer does not list this yard.', !svcOk || gone || reg ? '' : s === 'oldentry' ? fix('Replace the old entry', 'data-act="overlay" data-arg="oldentry"') : fix('Connect', `data-act="appconnect" data-arg="${id}"`), '+app link: 0.43.0');
      const np = projectsOf(f).length;
      add('In the app', !reg ? 'skip' : s === 'projects' ? 'fail' : 'ok', 'Projects are visible in Herdr', s === 'projects' ? `The yard has ${plural(np, 'project')}; Herdr has registered ${Math.max(np - 2, 0)}.` : '', s === 'projects' ? soon('sync: 0.43.0') + nb(fix('Refresh projects', `data-act="appsync" data-arg="${id}"`)) : '');
    }
    if (id === 'orca') {
      const paired = s === 'connected' || s === 'port';
      add('In the app', !svcOk || gone || s === 'tailscale' || s === 'ready' ? 'skip' : paired ? 'ok' : 'fail', 'Orca on this computer is paired with this yard', paired ? '' : 'Orca on this computer is not paired yet.', !svcOk || gone || paired || s === 'tailscale' ? '' : fix('Connect', `data-act="appconnect" data-arg="${id}"`), '+pairing: 0.43.0');
    }
    return out;
  }
  function appRowData(f, a) {
    const s = appState(f, a.id); const N = a.name, id = a.id, key = f.key;
    const k = 'ap-' + id; const act = (label, attrs, cls) => btn(label, `${attrs} data-k="${k}-go"`, 'sm' + (cls ? ' ' + cls : ''));
    const checks = appChecks(f, a, s); const firstFail = checks.find(c => c.state === 'fail');
    const r = { s, tone: 'stopped', sent: '', b: '', sw: null, mark: '', checks, fails: checks.filter(c => c.state === 'fail').length };
    const np = projectsOf(f).length;
    switch (s) {
      case 'na': r.sent = `${N} works with container yards only. This yard is a virtual machine.`; r.small = 'Orca and VS Code can open it.'; r.checks = []; break;
      case 'stopped': r.tone = 'unknown'; r.sent = 'Start the yard to see its apps.'; r.b = act('Start yard', `data-act="start" data-arg="${key}"`); r.sw = 'dis'; break;
      case 'starting': r.tone = 'busy'; r.sent = 'The yard is starting…'; r.sw = 'dis'; break;
      case 'off': r.sent = 'Not set up in this yard.'; r.sw = false; break;
      case 'working': r.tone = 'busy'; r.sent = S.appMsg || `Setting up ${N} in this yard…`; r.b = act('Details', 'data-act="overlay" data-arg="oprun"'); r.sw = 'busy'; break;
      case 'missing': r.tone = 'attn'; r.sent = `${N} is ready in this yard. ${N} is not installed on this computer.`; r.b = act('Get ' + N, `data-act="getapp" data-arg="${id}"`); r.sw = true; break;
      case 'elsewhere': r.tone = 'info'; r.sent = 'On in this yard. Veranda cannot see apps on other computers.'; r.b = act('Get ' + N, `data-act="getapp" data-arg="${id}"`); r.sw = true; break;
      case 'ready': r.tone = 'attn'; r.sw = true; r.mark = id === 'orca' ? '+pairing: 0.43.0' : '+app link: 0.43.0';
        r.sent = `Ready in this yard. Not connected to ${N} on this computer yet.`; r.b = act('Connect', `data-act="appconnect" data-arg="${id}"`, 'suggested');
        break;
      case 'connected': r.tone = 'ok'; r.sw = true; r.mark = id === 'orca' ? '+pairing: 0.43.0' : '+app link: 0.43.0';
        r.sent = (id === 'orca' ? 'Paired with Orca on this computer' : `Connected as “${machineName(f)}”`) + ` · ${np ? plural(np, 'project') : 'no projects yet'}.`; r.b = act('Open ' + N, `data-act="openapp" data-arg="${id}"`); break;
      case 'ok': r.tone = 'ok'; r.sent = 'Ready. Open a project from Overview.'; r.b = act('Show projects', 'data-tab="overview"', 'flat'); break;
      default: r.tone = 'attn'; r.sw = id === 'code' ? null : true; r.sent = firstFail ? firstFail.cause : ''; r.b = firstFail ? firstFail.b.replace(/data-k="fx-/, 'data-k="rowfx-') : '';
        if (s === 'oldentry' || s === 'nokey') r.mark = s === 'nokey' ? '+key grant: 0.43.0' : '+app link: 0.43.0';
    }
    return r;
  }
  function appRowHTML(f, a) {
    const r = appRowData(f, a); const id = a.id, N = a.name;
    const on = r.sw === true || r.sw === 'busy';
    const swi = r.sw === null ? '' : sw(on, `${N} in this yard`, `data-act="appplan" data-arg="${id}|${on ? 'off' : 'on'}" data-k="ap-${id}-sw"`, r.sw === 'dis' || r.sw === 'busy');
    const menu = id === 'code' || r.s === 'na' ? '' : btn(ic('more'), `data-act="pop" data-arg="app" data-app="${id}" aria-label="More actions for ${N}" aria-haspopup="menu" data-k="ap-${id}-more"`, 'sm flat icon');
/* Listed: what fails or is in progress, and what Veranda checks itself on this computer. A passed check of the host is not listed. */
    const shown = ['stopped', 'starting'].includes(r.s) ? [] : r.checks.filter(c => c.state === 'fail' || c.state === 'busy' || (c.own && c.state === 'ok')).filter(c => !(r.s === 'off' && c.state === 'fail'));
    const grp = []; shown.forEach(c => { if (!grp.includes(c.g)) grp.push(c.g); });
    const stc = c => c.state === 'ok' ? st('ok', { bare: true, label: 'Passed' }) : c.state === 'fail' ? st('attn', { bare: true, label: 'Needs attention' }) : c.state === 'busy' ? st('busy', { bare: true, label: 'In progress' }) : st('stopped', { bare: true, label: 'Not checked yet' });
    const line = c => `<div class="ckl${mc(c.mark)}">${stc(c)}<span class="rt"><b class="wrap2${c.state === 'skip' ? ' dim' : ''}">${c.title}</b>${c.state === 'fail' || c.state === 'busy' ? `<small>${c.cause}</small>` : c.state === 'skip' ? '<small>Checked once the earlier ones pass.</small>' : ''}</span><span class="rs">${c.mark ? mk(c.mark) : ''}${c.state === 'fail' ? c.b : ''}</span></div>`;
    const body = grp.map(g => `<div class="ckg"><h3>${g}</h3>${shown.filter(c => c.g === g).map(line).join('')}</div>`).join('');
    const when = S.checked ? 'checked just now' : 'checked 2 min ago';
    const label = r.s === 'off' ? 'Checks on this computer' : r.fails ? `${plural(r.fails, 'problem')} found · ${when}` : r.s === 'working' ? 'Being set up' : `No problems found · ${when}`;
    return `<div class="app" data-app-row="${id}" data-state="${r.s}">
      <div class="app-head"><span class="appic" aria-hidden="true">${id === 'code' ? ic('code') : N[0]}</span><span class="rt"><b>${N}</b><small>${a.what}</small></span><span class="rs">${swi}${menu}</span></div>
      <div class="app-st${mc(r.mark)}">${st(r.tone, { bare: true, label: r.tone === 'ok' ? 'OK' : '' })}<span class="rt"><b class="wrap2">${r.sent}</b>${r.small ? `<small>${r.small}</small>` : ''}</span><span class="rs">${r.mark ? mk(r.mark) : ''}${r.b}</span></div>
      ${shown.length ? disc(`ck-${f.key}-${id}`, label, body, r.fails > 0 && r.s !== 'off', 'app-ck') : r.checks.length && !['stopped', 'starting'].includes(r.s) ? `<p class="cap app-ck">${label}</p>` : ''}
    </div>`;
  }
  /* One line for the yard's Overview: the first thing a new user wants to know. */
  function appsSummary(f) {
    const rows = VD.apps.filter(a => a.id !== 'code').map(a => ({ a, s: appState(f, a.id) }));
    if (rows.some(r => r.s === 'stopped' || r.s === 'starting')) return ['info', 'Apps: start the yard to see them', 'Agent workspaces and editors on your computer'];
    const word = r => r.a.name + ' ' + (r.s === 'connected' ? 'connected' : r.s === 'off' ? 'off' : r.s === 'working' ? 'being set up' : r.s === 'ready' ? 'not connected' : r.s === 'missing' || r.s === 'elsewhere' ? 'not on this computer' : 'needs attention');
    const shown = rows.filter(r => r.s !== 'na');
    const bad = shown.some(r => ATTN.includes(r.s) || r.s === 'ready' || r.s === 'missing');
    const none = !shown.some(r => r.s === 'connected');
    return [bad || none ? 'attn' : 'ok', none && shown.every(r => r.s === 'off') ? 'Apps: none connected' : 'Apps: ' + shown.map(word).join(', '), 'Agent workspaces and editors on your computer'];
  }
  function appsPage(f) {
    const tools = toolsOf(f.key); const running = ystate(f.h, f.y) === 'running';
    return {
      body: `<div class="phead"><div class="ptop"><div><h1 tabindex="-1">Apps</h1><div class="meta"><span>Apps that open this yard: agent workspaces and editors on your computer.</span></div></div>
        <div class="acts">${btn(ic('refresh') + ' Check again', 'data-act="recheck" data-k="ap-recheck"')}</div></div></div>
      <section class="group"><div class="ghead"><h2>Apps on your computer</h2></div><div class="blist apps">${VD.apps.map(a => appRowHTML(f, a)).join('')}</div></section>
      <section class="group"><div class="ghead"><h2>Coding tools in this yard</h2></div><p class="gdesc">A coding tool asks you to sign in the first time you start it in your app, once per yard.</p>
        <div class="blist">${tools.map(t => `<div class="brow"><span class="appic" aria-hidden="true">${t.name[0]}</span><span class="rt"><b>${t.name}</b><small>${!running ? 'Start the yard to see its state.' : t.on ? 'Ready in this yard.' : 'Off.'}</small></span><span class="rs">${src('integration.status')}${sw(t.on, t.name + ' in this yard', `data-act="plan" data-arg="tool" data-tool="${t.id}" data-k="tl-${t.id}"`, !running)}</span></div>`).join('')}</div></section>
      <div class="pfoot">${btn('Save report', 'data-act="report" data-k="ap-report"', 'flat sm')}<span class="cap">Writes the check results to a file for support.</span></div>`
    };
  }

  function yardOverview(f) {
    const { h, y, key } = f; const s = ystate(h, y); const off = h.status === 'offline';
    const can = s === 'running' && !off; const dis = can ? '' : ' disabled';
    const bad = s === 'invalid';
    const power = off || bad ? '' : s === 'running' ? btn(ic('power') + ' Stop…', `data-act="stop" data-arg="${key}" data-k="y-stop"`) : s === 'stopped' ? btn(ic('power') + ' Start', `data-act="start" data-arg="${key}" data-k="y-start"`, 'suggested') : btn(ic('power') + ' ' + STM[s][1] + '…', 'disabled');
    const cli = (h.id === 'local' ? '' : h.hostId + '/') + y.name;
    const list = projectsOf(f); const np = list.length;
    const as = appsSummary(f);
    const problems = y.findings
      ? chk('attn', `Problems: ${y.findings} found${y.sec ? ', 1 of them about security' : ''}`, 'Checked 12 min ago', 'yard.readiness', '', '+problem texts: 0.43.0')
        + (y.sec ? `<div class="brow wrapn needs soon"><span class="hpad"></span><span class="rt"><b class="wrap2">A security check of this yard did not pass</b><small>${h.label} keeps the details and does not send them.${V.adv ? ` Advanced: <span class="mono">yard -Y ${cli} security</span>` : ''}</small></span></div>` : '')
        + (y.findings > (y.sec ? 1 : 0) ? `<div class="brow wrapn needs soon"><span class="hpad"></span><span class="rt"><b class="wrap2">Web preview is not running</b><small>Previews of web projects in this yard do not open until it runs.</small></span><span class="rs">${btn('Start again…', 'data-act="plan" data-arg="findfix" data-k="y-findfix"', 'sm')}</span></div>` : '')
      : chk('ok', 'Problems: none found', 'Checked 12 min ago', 'yard.readiness');
    const add = btn(ic('plus') + ' Add project', `data-act="overlay" data-arg="addproject" data-k="y-addp"${can ? '' : ' disabled'}`, 'sm');
    const projects = list.map(p => `<div class="brow compact">${ic('folder')}<span class="rt"><b>${p.name}</b><small>${p.mode === 'sync' ? 'copied from a folder' : p.mode === 'bind' ? 'folder used in place' : 'from Git'}${p.target ? ' · environment ' + p.target : ''}</small></span><span class="rs">${btn(ic('code'), `data-act="code" data-arg="${key}|${p.name}" aria-label="Open ${p.name} in VS Code" title="Open in VS Code"${dis}`, 'sm flat icon')}${btn(ic('terminal'), `data-act="shell" data-arg="${key}|${p.name}" aria-label="Open a terminal in ${p.name}" title="Open a terminal in this project"${dis}`, 'sm flat icon')}</span></div>`).join('');
    const facts = `<dl class="facts"><dt>Type</dt><dd>${y.kind === 'vm' ? 'virtual machine' : 'container'}</dd><dt>Starts with its host</dt><dd>no</dd><dt>Address</dt><dd class="mono">${s === 'wait' ? 'waiting' : s === 'running' ? '10.158.40.21' : 'none'}</dd>${V.adv ? `<dt>Desired power</dt><dd>${y.state === 'stopped' ? 'stopped' : 'running'}</dd><dt>Developer user</dt><dd class="mono">dev</dd><dt>SSH port on the host</dt><dd class="mono">${y.port}</dd><dt>Image</dt><dd class="mono">images:debian/13</dd><dt>Yard ID</dt><dd class="mono">y-4c1e9a…</dd>` : ''}</dl>`;
    return {
      body: `<div class="phead"><div class="ptop"><div><h1 tabindex="-1">${y.name}</h1><div class="meta">${st(off ? 'unknown' : s, off ? { label: 'Last seen ' + STM[y.state][1].toLowerCase() } : {})}<span>${y.kind === 'vm' ? 'virtual machine' : y.kind}</span><span>on ${h.label}</span></div></div>
        <div class="acts">${power}</div></div></div>
      <section class="group"><div class="ghead"><h2>Checks</h2></div><div class="blist">
        ${bad ? chk('error', 'Settings: “Memory limit” is not valid', `The value “12 GB” saved for yard ${y.name} is not a size. Expected a number with a unit, for example 12GiB.`, 'configuration', 'data-act="setting" data-arg="LIMITS_MEMORY" data-k="ck-config"', '+settings check: 0.43.0')
          + `<div class="brow wrapn needs soon"><span class="rt"><b class="wrap2">Next: correct the value or reset it</b><small>Starting, stopping and changing ${y.name} wait until its settings load. The other yards of ${h.label} work as usual.</small></span><span class="rs">${btn('Edit setting…', 'data-act="setting" data-arg="LIMITS_MEMORY" data-k="y-fix"', 'sm suggested')}</span></div>`
          + chk('unknown', 'Problems: not checked', 'Last checked today 08:40', 'yard.readiness') : `
        ${chk(as[0], as[1], as[2], 'resource.list', 'data-tab="apps" data-k="ck-apps"', off ? '' : '+app link: 0.43.0')}
        ${chk(np ? 'info' : 'attn', np ? `Projects: ${np} in this yard` : 'Projects: none yet', np ? 'Listed below' : 'Add one to start working', 'owner.inventory', '', '', np || !can ? '' : btn('Add project', 'data-act="overlay" data-arg="addproject" data-k="ck-addp"', 'sm'))}
        ${problems}
        ${chk('info', 'Settings: 8 changed from the defaults', V.adv ? '4 saved locally · 4 from the Git repository' : 'Ports, limits and tools of this yard', 'settings.list', `data-tab="settings" data-k="ck-settings"`)}
        ${key === WEB ? chk('attn', 'Environments: android needs setup', 'The default environment is ready', 'profile.list', `data-tab="envs" data-k="ck-envs"`) : ''}
        ${h.yards.length > 1 || V.adv ? chk('info', 'Network: separated from other yards, linked with default', 'Set on the host', 'network.status', `data-host="${h.id}" data-tab="network" data-k="ck-network"`, '+network.status: 0.43.0') : ''}`}
      </div></section>
      <section class="group"><div class="ghead"><h2>Projects <span class="cap">${np}</span></h2>${bad || off ? '' : add}</div><p class="gdesc">In this yard, as ${h.label} reports them. Open a project in your app from the <button type="button" class="lnk" data-tab="apps" data-k="y-toapps">Apps</button> section.</p>
        ${np ? `<div class="blist">${projects}</div>` : `<div class="ghost empty"><span>No projects in this yard yet.</span>${can ? btn(ic('plus') + ' Add project', 'data-act="overlay" data-arg="addproject" data-k="y-addp2"', 'suggested') : ''}</div>`}</section>
      <section class="group">${disc('ydet', 'Details', `<div class="blist">${facts}</div>`, V.adv)}</section>`
    };
  }

  /* Environments: the profiles without the apps and the coding tools. */
  function envsPage(f) {
    const base = VD.profiles.filter(p => p.sel).map(p => p.n);
    const draft = S.draft || base;
    const diff = [...draft.filter(n => !base.includes(n)).map(n => '+' + n), ...base.filter(n => !draft.includes(n)).map(n => '−' + n)];
    const gh = S.ghOn[f.h.id];
    const row = p => {
      const needGh = p.gh && !gh;
      return `<div class="brow wrapn"><button type="button" class="ck" role="checkbox" aria-checked="${draft.includes(p.n)}" aria-label="Use environment ${p.n}" data-act="ptoggle" data-arg="${p.n}" data-k="pf-${p.n}"${p.off || needGh ? ' disabled' : ''}>${ic('check')}</button><span class="rt"><b>${p.n}</b><small>${needGh ? `Needs the GitHub connection of ${f.h.label}.` : p.off ? 'This host is not set up for it.' : draft.includes(p.n) ? 'Turned on for this yard.' : 'Off.'}${V.adv ? ` <span class="mono">${p.why}</span>` : ''}</small></span><span class="rs">${needGh ? soon('secret intake: 0.43.0') + nb(btn('Connect GitHub…', 'data-act="overlay" data-arg="github" data-k="pf-gh"', 'sm')) : st(p.st === 'ok' ? 'ok' : p.st, { label: p.gh && gh ? 'Off' : p.conv })}${p.prov && draft.includes(p.n) && p.st === 'attn' ? btn('Set up…', 'data-act="plan" data-arg="provision" data-k="pf-prov"', 'sm') : ''}</span></div>`;
    };
    return {
      bottom: diff.length ? `<div class="actionbar"><p>Selection changed: <span class="mono">${diff.join(' ')}</span>. Turning an environment off does not uninstall anything.</p>${btn('Discard', 'data-act="pdiscard"', 'sm')}${btn('Review change', 'data-act="plan" data-arg="profsel"', 'sm suggested')}</div>` : '',
      body: `<div class="phead"><h1 tabindex="-1">Environments</h1><div class="meta"><span>Toolchains prepared in yard <b>${f.y.name}</b> on ${f.h.label}.</span>${V.adv ? `<span>Requested: <span class="mono">${base.join(' ')}</span></span>` : ''}</div></div>
      <section class="group"><div class="ghead"><h2>Environments</h2>${needs('descriptions: RPC')}</div><p class="gdesc">A tick turns an environment on for this yard. The state on the right is what ${f.h.label} found in the running yard.</p><div class="blist">${VD.profiles.map(row).join('')}</div></section>
      <section class="group"><div class="blist"><button type="button" class="brow" data-tab="apps" data-k="pf-apps">${ic('apps')}<span class="rt"><b>Herdr, Orca and coding tools</b><small>Turned on and off in Apps</small></span>${ic('next', 'dim')}</button></div></section>`
    };
  }

  P.yard = function () {
    const f = findYard(S.y); const { h, y, key } = f; const s = ystate(h, y); const off = h.status === 'offline';
    const pg = off ? yardOverview(f) : S.tab === 'settings' ? settingsPage() : S.tab === 'envs' ? envsPage(f) : S.tab === 'apps' && s !== 'invalid' ? appsPage(f) : yardOverview(f);
    let banner = '';
    if (off) banner = `<div class="banner warn"><p>${h.label} is unreachable. This is the yard as last seen ${h.seen}.</p>${btn('Try again', 'data-act="toast" data-arg="' + h.label + ' did not answer within 10 s."', 'sm')}</div>`;
    else if (s === 'invalid') banner = `<div class="banner err"><p>The settings of ${y.name} do not load. The other yards of ${h.label} are not affected.</p></div>`;
    else if (s === 'wait') banner = `<div class="banner"><p>Starting: the yard is running and waiting for its network address.</p></div>`;
    else if (s === 'unknown') banner = `<div class="banner warn"><p>The state is unknown until it is refreshed.</p>${btn('Refresh state', 'data-act="unkrefresh"', 'sm')}</div>`;
    const as = off ? [] : appsSummary(f);
    const mark = t => s === 'invalid' ? (t === 'envs' || t === 'apps' ? '' : 'error') : t === 'overview' && y.findings ? 'attn' : t === 'envs' && key === WEB ? 'attn' : t === 'apps' && as[0] === 'attn' ? 'attn' : '';
    return Object.assign(pg, { title: y.name, sub: h.label, menu: 'yard', banner, tabs: off ? null : YARD_TABS.map(t => ({ id: t[0], t: t[1], i: t[2], short: t[3], mark: mark(t[0]), mt: s === 'invalid' ? 'Settings do not load' : 'Needs attention' })) });
  };

  function hostOverview(h) {
    const isLocal = h.id === 'local'; const r = repoState(h);
    const repoRow = r === 'none' ? chk('info', 'Shared settings: not set up', 'The settings of this host are kept on it only', 'host.sync.status', 'data-tab="repo" data-k="ck-repo"')
      : r === 'behind' ? chk('attn', 'Shared settings: 2 newer changes are waiting', 'As of the last look, today 09:12', 'host.sync.status', 'data-tab="repo" data-k="ck-repo"')
      : r === 'diverged' ? chk('error', 'Shared settings: this host differs from the shared copy', '1 change made here, 2 made elsewhere', 'host.sync.status', 'data-tab="repo" data-k="ck-repo"')
      : chk('ok', 'Shared settings: up to date', 'As of the last look, today 09:12', 'host.sync.status', 'data-tab="repo" data-k="ck-repo"');
    const trustRow = h.id === 'atlas' ? chk('attn', 'Secrets: 1 conflict to resolve', 'Shared with 2 hosts · 12 secrets · harbor failed to sync twice', 'credential.status', 'data-tab="trust" data-k="ck-trust"')
      : h.fresh ? chk('info', 'Keys and secrets: nothing shared yet', 'No other host is trusted and no secret is stored', 'credential.status', 'data-tab="trust" data-k="ck-trust"')
      : chk('ok', 'Secrets: in sync', 'Shared with 1 host · 12 secrets · no conflicts', 'credential.status', 'data-tab="trust" data-k="ck-trust"');
    const cont = h.yards.filter(y => y.kind !== 'vm'); const linked = cont.filter(y => LINKED.includes(appRaw(h.id + '/' + y.name, 'herdr'))).length;
    return {
      body: `<div class="phead"><div class="ptop"><div><h1 tabindex="-1">${h.label}</h1><div class="meta">${st('ok')}${isLocal ? '<span>Yards run on this computer</span>' : `<span class="mono">${h.dest}</span>`}${V.adv ? `<span>Host ID <span class="mono">${h.hostId}</span></span>` : ''}</div></div></div></div>
      <section class="group"><div class="ghead"><h2>Checks</h2></div><div class="blist">
        ${isLocal ? chk('ok', 'Connection: on this computer', 'Veranda talks to Subyard here directly', 'connection store') : chk('ok', 'Connection: this is the server you confirmed', `Its key is checked at every connection${V.adv ? ` · ED25519 <span class="mono">SHA256:${h.fp}</span>` : ''}`, 'connection store', 'data-tab="trust" data-k="ck-conn"')}
        ${chk('ok', `Subyard ${h.engine}: works with this Veranda`, `No update or repair is waiting${V.adv ? ` · contract revision ${h.rev}` : ''}`, 'release.readiness')}
        ${cont.length ? chk('info', `Apps: Herdr is connected to ${linked} of ${plural(cont.length, 'yard')}`, 'Open a yard to see its apps', 'resource.list', '', '+app link: 0.43.0') : ''}
        ${repoRow}${trustRow}
        ${h.yards.length > 1 || V.adv ? chk('info', 'Network: yards are separated, 2 links', 'Applied', 'network.status', 'data-tab="network" data-k="ck-net"', '+network.status: 0.43.0') : ''}
      </div></section>
      <section class="group"><div class="ghead"><h2>Yards <span class="cap">${h.yards.length}</span></h2></div><div class="blist">${h.yards.map(y => yardRow(h, y)).join('')}<button type="button" class="brow" data-act="overlay" data-arg="createyard" data-k="create">${ic('plus')}<span class="rt"><b>Create yard…</b></span></button></div></section>`
    };
  }
  function noSubyardPage() {
    return {
      title: 'This computer', sub: 'Not set up', menu: '',
      body: `<div class="status"><span class="big">${ic('computer')}</span><h1 tabindex="-1">Subyard is not on this computer</h1><p>Your yards run on servers. They can run here too: Veranda installs Subyard and creates a yard on this computer. It needs GNU/Linux.</p><div class="acts">${btn('Set up this computer…', 'data-act="setup" data-arg="install" data-k="ns-setup"', 'suggested pill')}</div></div>
      ${support('ns', 'Subyard was not found on this computer · Veranda 0.1.0', '<span class="mono">transport_unavailable</span> · needs Yard RPC contract revision 7')}`
    };
  }
  P.host = function () {
    const h = findHost(S.h);
    if (h.status === 'none') return noSubyardPage();
    if (h.status === 'offline') return {
      title: h.label, sub: 'Unreachable', menu: 'host',
      body: `<div class="status"><span class="big warn">${ic('s-offline')}</span><h1 tabindex="-1">Can’t reach ${h.label}</h1><p>The server did not answer on port 22 within 10 seconds. Veranda tries again only when you ask.</p><div class="acts">${btn('Try again', 'data-act="toast" data-arg="' + h.label + ' did not answer within 10 s." data-k="retry"', 'suggested pill')}${btn('Save report', 'data-act="report"', 'pill')}</div><p class="cap">Last answered ${h.seen}</p></div>
      ${support('unr', `<span class="mono">${h.dest}</span> · last answered ${h.seen}`, 'error code <span class="mono">transport_unavailable</span>')}
      <section class="group"><div class="ghead"><h2>Yards as last seen <span class="cap">${h.seen}</span></h2></div><p class="gdesc">Actions and the sections of this host are off until it answers. The list is kept until Veranda closes.</p><div class="blist">${h.yards.map(y => yardRow(h, y)).join('')}</div></section>`
    };
    const pg = S.tab === 'settings' ? settingsPage() : S.tab === 'repo' ? repoPage(h) : S.tab === 'trust' ? trustPage(h) : S.tab === 'network' ? networkPage(h) : hostOverview(h);
    const marks = hostMarks(h);
    return Object.assign(pg, { title: h.label, sub: h.id === 'local' ? '' : h.dest, menu: 'host', tabs: hostTabs(h).map(t => { const m = marks.find(x => x.tab === t[0]); return { id: t[0], t: t[1], i: t[2], short: t[3], mark: m ? m.s : '', mt: m ? m.t : '' }; }) });
  };

  P.errkey = function () {
    const h = findHost(S.h);
    return {
      title: h.label, sub: 'Key changed', menu: 'host',
      body: `<div class="status"><span class="big err">${ic('s-key')}</span><h1 tabindex="-1">This server’s key changed</h1><p>${h.label} showed a different key than the one you confirmed. Veranda stopped before signing in, and nothing was sent to the server.</p></div>
      <div class="blist"><div class="brow"><span class="rt"><small>Key you confirmed</small><span class="fp">SHA256:u7Qm 3kXe Rw2T 9fLp 0aZd HcN4 yB8s VgJ1 oKt5 Mi6W xE7</span></span></div><div class="brow"><span class="rt"><small>Key shown now</small><span class="fp"><i>SHA256:Zp4c Tn8V b1Ly Gq7h Dw2R sA9k eU3m XoF6 jI0P rC5N tH4</i></span></span></div></div>
      <p class="dim" style="font-size:13.5px">This is expected after the server was reinstalled. If that did not happen, do not accept the new key: somebody may be listening in on the connection.</p>
      <div class="status" style="padding-top:0"><div class="acts">${btn('Review new key…', 'data-nav="connect-key" data-repair="1" data-k="ek-review"', 'pill')}${btn('Copy both fingerprints', 'data-act="toast" data-arg="Fingerprints copied"', 'pill')}${btn('Remove server…', 'data-act="toast" data-arg="Remove asks for confirmation; it deletes only Veranda’s saved connection."', 'pill')}</div></div>`
    };
  };

  P.errmissing = function () {
    return {
      title: 'sandbox', sub: 'This computer',
      body: `<div class="status"><span class="big">${ic('s-unknown')}</span><h1 tabindex="-1">Yard “sandbox” is no longer here</h1><p>This computer no longer has that yard. It was removed outside Veranda. Nothing was created or changed.</p><div class="acts">${btn('Show yards on this computer', 'data-host="local" data-k="em-show"', 'suggested pill')}${btn('Create a yard…', 'data-host="local"', 'pill')}</div><p class="cap">Veranda opened this page because “sandbox” was the yard selected when it last closed.</p></div>`
    };
  };

  /* Parts of the connect flow that the first-run assistant reuses. */
  const FP_NEW = 'Hq3n Vb7Y k2Md Rs9e Lw4T pF6a Xc1Z uJ8g Eo5i Nt0B yK2';
  const fpWhere = () => `<div class="brow">${st('info', { bare: true })}<span class="rt"><b class="wrap2">Where to find it</b><small>In your provider’s web console, on the page of this server, or on another computer that already works with this server.</small>${V.adv ? `<small>Advanced: on the server itself, <span class="mono">ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub</span></small>` : ''}</span></div>`;
  function keygenBlock() {
    return S.keymade
      ? `<div class="blist"><div class="brow">${st('ok', { bare: true, label: 'Done' })}<span class="rt"><b class="wrap2">Key created</b><small>It stays on this computer. Veranda never reads its private part.</small></span></div>
          <div class="brow wrapn">${st('info', { bare: true })}<span class="rt"><b class="wrap2">One step outside Veranda: add the public key to your server</b><small>Paste it where your provider’s web console asks for an SSH key, then continue.</small></span><span class="rs">${btn(ic('copy') + ' Copy public key', 'data-act="toast" data-arg="Public key copied" data-k="kg-copy"', 'sm')}</span></div></div>`
      : `<div class="blist"><div class="brow wrapn">${st('attn', { bare: true })}<span class="rt"><b class="wrap2">This computer has no key for servers yet</b><small>A server recognises this computer by a key, not by a password. Veranda creates one with the system’s own tool.</small></span><span class="rs">${btn('Create a key for this computer', 'data-act="keygen" data-k="kg-make"', 'sm suggested')}</span></div></div>`;
  }
  P.connect = function () {
    const repair = S.repair; const host = repair ? 'forge.example' : (S.dest.replace(/^.*@/, '').replace(/:\d+$/, '') || 'quarry.example');
    const stepper = `<div class="stepper" aria-label="Step ${S.step} of 3">${['Address', 'Server key', 'Checks'].map((t, i) => `<b class="${i + 1 === S.step ? 'cur' : i + 1 < S.step ? 'done' : ''}"><i>${i + 1 < S.step ? ic('check') : i + 1}</i>${t}</b>${i < 2 ? ic('next') : ''}`).join('')}</div>`;
    let body;
    if (S.step === 1) body = `<div class="blist"><div class="erow"><label for="c-dest">Server address</label><input id="c-dest" data-k="c-dest" type="text" value="${esc(S.dest)}" placeholder="user@server.example" autocomplete="off" spellcheck="false"></div><div class="erow"><label for="c-name">Name in Veranda (optional)</label><input id="c-name" data-k="c-name" type="text" placeholder="${esc(host)}" autocomplete="off"></div></div>
      ${S.cerr ? `<div class="blist"><div class="brow">${st('offline', { bare: true })}<span class="rt"><b class="wrap2">Couldn’t reach ${esc(host)} on port 22</b><small>No answer within 10 seconds. Check the address and your network, then try again.${V.adv ? ' <span class="mono">ssh_probe_failed</span>' : ''}</small></span></div></div>` : ''}
      ${S.nokey ? keygenBlock() : ''}
      <p class="cap">Veranda signs in with this computer’s key and never sees a password or the private part of the key. Add the port after a colon if your provider gave you one.</p>
      <div class="acts" style="display:flex;gap:10px;justify-content:flex-end">${btn('Cancel', 'data-nav="hosts"')}${btn(S.cerr ? 'Try again' : 'Continue', 'data-act="cnext" data-k="c-next"' + (S.nokey && !S.keymade ? ' disabled' : ''), 'suggested')}</div>`;
    else if (S.step === 2) body = `<p>${repair ? `You are replacing the key you confirmed for <b>${host}</b>. Compare the new fingerprint before you accept it.` : `This is the first connection to <b>${esc(host)}</b>. Only its public key has been requested so far.`}</p>
      <div class="blist"><div class="brow"><span class="rt"><small>Key fingerprint (ED25519)</small><span class="fp">SHA256:${repair ? 'Zp4c Tn8V b1Ly Gq7h Dw2R sA9k eU3m XoF6 jI0P rC5N tH4' : FP_NEW}</span></span><span class="rs">${copy('Fingerprint')}</span></div>
      ${fpWhere()}</div>
      <div><h3>Accepting will</h3><div class="blist"><ul class="cons"><li>${repair ? 'replace the key Veranda remembers' : 'make Veranda remember this key'} for ${esc(host)};</li><li>sign in with this computer’s key and read the server’s yards;</li><li>change nothing on the server.</li></ul></div></div>
      <div class="acts" style="display:flex;gap:10px;justify-content:flex-end">${btn('Cancel', repair ? 'data-nav="err-key" data-k="c-cancel" data-af' : 'data-nav="hosts" data-k="c-cancel" data-af')}${btn(repair ? 'Accept new key and reconnect' : 'Accept and connect', (repair ? 'data-act="repairdone"' : 'data-nav="connect-done"') + ' data-k="c-accept"', 'suggested')}</div>`;
    else {
      const ok = (t, d) => `<div class="brow">${st('ok', { bare: true, label: 'Passed' })}<span class="rt"><b>${t}</b><small>${d}</small></span></div>`;
      const stop = (t, d, b) => `<div class="brow wrapn needs soon">${st('attn', { bare: true, label: 'Stopped here' })}<span class="rt"><b class="wrap2">${t}</b><small>${d}</small></span><span class="rs">${soon('installer: 0.43.0')}${b}</span></div>`;
      const v = S.cvar;
      body = `<div class="blist">${ok('Server key confirmed', V.adv ? 'ED25519 · SHA256:Hq3n…yK2' : 'Veranda remembers it for the next connection')}${ok('Signed in with this computer’s key', 'dev@quarry.example')}
        ${v === 'nosub' ? stop('This server has no Subyard', 'Veranda can install it. Nothing is saved until then.', btn('Install Subyard…', 'data-act="install" data-arg="install" data-k="c-install"', 'sm suggested'))
        : v === 'old' ? stop('Subyard 0.42.1 on this server is too old for this Veranda', 'Veranda needs Subyard 0.43.0 or newer. Nothing is saved until then.', btn('Update Subyard…', 'data-act="install" data-arg="update" data-k="c-install"', 'sm suggested'))
        : ok('Subyard works with this Veranda', 'Subyard 0.43.1' + (V.adv ? ' · contract revision 7' : '')) + ok('Found 6 yards', V.adv ? 'Host ID quarry' : 'They appear in the navigator')}</div>
      <div class="acts" style="display:flex;gap:10px;justify-content:flex-end">${v ? btn('Cancel', 'data-nav="hosts"') : btn('Connect another', 'data-nav="connect"') + btn('Open quarry.example', 'data-host="quarry" data-k="c-open"', 'suggested')}</div>`;
    }
    return {
      title: repair ? 'Review new key' : 'Connect a server', sub: '',
      body: `<div class="phead"><h1 tabindex="-1">${repair ? 'Review new key' : 'Connect a server'}</h1>${stepper}</div>${body}`
    };
  };

  /* ---------- settings ---------- */
  const WHEN = { 'next command': 'at once', 'yard init': 'after “Apply settings”', 'config apply': 'after “Apply settings”' };
  function srcTag(s) {
    if (!V.adv) return s.src === 'default' ? '' : '<span class="tag">changed</span>';
    return s.src === 'default' ? '<span class="tag">default</span>' : `<span class="tag${s.store === 'Git' ? ' acc' : ''}">${s.src} · ${s.store}</span>`;
  }
  const setFilter = (s, f) => f === 'all' || (f === 'changed' && s.src !== 'default') || (f === 'git' && s.store === 'Git') || (f === 'local' && s.store === 'local') || (f === 'init' && s.applies === 'yard init' && s.src !== 'default');
  function settingsList(limit) {
    const q = S.sq.trim().toLowerCase(); const f = S.sf;
    let list = curSettings().filter(s => setFilter(s, f) && (!q || s.n.toLowerCase().includes(q) || s.desc.toLowerCase().includes(q) || s.v.toLowerCase().includes(q)));
    if (limit) list = list.slice(0, limit);
    const gk = V.adv ? 'owner' : 'grp';
    const groups = [...new Set(list.map(s => s[gk]))];
    if (!list.length) return `<div class="ghost">${S.sq ? `No setting matches “${esc(S.sq)}” in this filter.` : 'No setting is in this filter.'}</div>`;
    const row = s => {
      const attrs = s.tab && scope().yard ? `data-tab="${s.tab}"` : `data-act="setting" data-arg="${s.n}"`;
      const name = V.adv ? `<b class="setname">${s.n}</b><small>${s.desc} · ${s.type} · applies: ${s.applies}</small>` : `<b class="wrap2">${s.desc}</b><small><span class="mono">${s.n}</span> · ${s.where && scope().yard ? s.where : 'takes effect ' + WHEN[s.applies]}</small>`;
      return `<button type="button" class="brow wrapn" ${attrs} data-k="set-${s.n}"><span class="rt">${name}</span><span class="rs">${s.bad ? st('error', { label: 'Not valid' }) : ''}${s.kind === 'file' ? '<span class="cap">file</span>' : `<span class="setval">${esc(s.v)}</span>`}${srcTag(s)}${ic('next', 'dim')}</span></button>`;
    };
    return groups.map(o => `<section class="group"><div class="ghead"><h2>${V.adv ? `<span class="mono">${o}</span>` : o}</h2></div><div class="blist">${list.filter(s => s[gk] === o).map(row).join('')}</div></section>`).join('');
  }
  function settingsPage() {
    const sc = scope(); const n = k => curSettings().filter(s => setFilter(s, k)).length;
    const chip = (id, label, c) => `<button type="button" class="chip" data-act="sf" data-arg="${id}" aria-pressed="${S.sf === id}" data-k="sf-${id}">${label} <b>${c}</b></button>`;
    return {
      body: `<div class="phead"><h1 tabindex="-1">Settings</h1><div class="meta"><span>${sc.yard ? `What applies to yard <b>${sc.y.name}</b> on ${sc.h.label}` : `Values of <b>${sc.h.label}</b> and values shared by all hosts`}</span>${soon('descriptions: 0.43.0')}</div>
        <label class="entry">${ic('search')}<span class="sr">Search settings</span><input type="text" id="set-q" data-k="set-q" placeholder="Search by name or value" value="${esc(S.sq)}" autocomplete="off" spellcheck="false"></label>
        <div class="chips" role="group" aria-label="Filter settings">${chip('changed', 'Changed', n('changed'))}${V.adv ? chip('git', 'From Git', n('git')) + chip('local', 'Local', n('local')) + (sc.yard ? chip('init', 'Applies: yard init', n('init')) : '') : ''}${chip('all', 'All', 64)}</div></div>
      <div id="set-list" style="display:grid;gap:22px">${settingsList()}${S.sf === 'all' && !S.sq ? '<div class="ghost">The rest of the 64 settings are at their defaults. The real list shows all of them.</div>' : ''}</div>`
    };
  }

  /* ---------- host sections: repository, keys and secrets, network ---------- */
  function repoPage(h) {
    const r = repoState(h); const div = r === 'diverged';
    const head = `<div class="phead"><h1 tabindex="-1">Shared settings</h1><div class="meta"><span>Settings of <b>${h.label}</b> that are kept in a Git repository, with their history. Secrets are never in it.</span></div></div>`;
    if (r === 'none') return { body: `${head}<div class="blist"><div class="brow wrapn">${ic('git')}<span class="rt"><b class="wrap2">No repository is connected</b><small>Connect a private Git repository to keep the history of your settings and to share them with other hosts. Nothing is sent or fetched by itself.</small></span><span class="rs">${src('host.sync.status')}${btn('Connect…', 'data-act="overlay" data-arg="repoconnect" data-k="rp-connect"', 'suggested')}</span></div></div>` };
    /* history: one commit = hash, subject, time and the settings it changed; file settings show the name only */
    const label = n => { const s = VD.settings.find(x => x.n === n); return V.adv || !s ? `<span class="mono">${n}</span>` : `<span>${s.desc}</span>`; };
    const chg = c => `<span class="chg">${label(c[0])}<span class="cap">${c[1]}</span>${c[2] === null ? '<span class="cap">file setting, contents not shown</span>' : `<span class="arrow"><span class="mono">${esc(c[2])}</span>${ic('arrow')}<b class="mono">${esc(c[3])}</b></span>`}</span>`;
    const commit = (c, tag, cls) => `<div class="brow commit"><span class="rt"><b class="wrap2">${V.adv ? `<span class="mono dim">${c[0]}</span> ` : ''}${c[1]}</b><small>${c[2]}</small>${c[3].map(chg).join('')}</span>${tag ? `<span class="rs"><span class="tag${cls ? ' ' + cls : ''}">${tag}</span></span>` : ''}</div>`;
    const IN = [['9c41e07', 'Raise memory for the web yard', 'today 08:51', [['LIMITS_MEMORY', 'yard web', '12GiB', '16GiB']]], ['7be03d2', 'Move the preview port, update Lathe settings', 'yesterday 17:20', [['WEB_PREVIEW_HOST_PORT', 'all hosts', 'unset', '32240'], ['agents/lathe/settings.json', 'all hosts', null]]]];
    const OUT = [['e5d20aa', 'Give web a little more memory', 'today 10:02 · made on this host', [['LIMITS_MEMORY', 'yard web', '12GiB', '14GiB']]]];
    const HIST = [['4f2a91c', 'Use the Debian 13 image', '21 Dec', [['YARD_IMAGE', h.label, 'images:debian/12', 'images:debian/13']]], ['a1d7f30', 'Set the connection port', '18 Dec', [['SSH_PORT', h.label, '2222', '2230']]], ['3c9e5b8', 'Turn on Plumb next to Lathe', '15 Dec', [['CODING_TOOL_INTEGRATIONS', 'all hosts', 'lathe', 'lathe plumb']]]];
    const sub = (t, n) => `<h3 class="subh">${t}${n ? ` <span class="cap">${n}</span>` : ''}</h3>`;
    const fetchRow = `<div class="brow compact wrapn needs soon"><span class="rt"><small>Shown as of the last look, today 09:12. Refresh asks the Git server and changes nothing on the host.</small></span><span class="rs">${soon('online fetch: 0.43.0')}${btn(ic('refresh') + ' Refresh', div ? 'data-nav="repo" data-k="rp-fetch"' : `data-act="toast" data-arg="Looked again: ${r === 'behind' ? 'still 2 changes waiting' : 'up to date'}" data-k="rp-fetch"`, 'sm')}</span></div>`;
    const status = div
      ? `<div class="blist"><div class="brow" style="align-items:flex-start">${st('error', { bare: true, label: 'Differs' })}<span class="rt"><b class="wrap2">The settings saved on this host differ from the shared copy</b><small>One change was made here and two elsewhere, and they cannot be combined by themselves. Applying and sharing settings are off until the two versions agree.</small></span><span class="rs">${src('host.sync.status')}</span></div>
          <div class="brow" style="align-items:flex-start">${ic(hicon(h))}<span class="rt"><b class="wrap2">On this host: 1 change</b><small>“Give web a little more memory”, made today 10:02 and not shared. One more change is not saved yet.</small></span></div>
          <div class="brow" style="align-items:flex-start">${ic('git')}<span class="rt"><b class="wrap2">In the shared copy: 2 changes</b><small>“Raise memory for the web yard” and “Move the preview port, update Lathe settings”, made on other hosts.</small></span></div>
          <div class="brow wrapn needs soon">${ic('pull')}<span class="rt"><b class="wrap2">Take the shared version and set mine aside</b><small>The change made here is kept in a copy on this host. Nothing is deleted, and the other hosts are not affected.</small></span><span class="rs">${soon('resolve: 0.43.0')}${btn('Take the shared version…', 'data-act="plan" data-arg="takeshared" data-k="rp-take"', 'suggested')}</span></div>
          ${fetchRow}</div>
        ${disc('rpdet', 'Details', `<div class="blist"><div class="brow needs soon" style="align-items:flex-start"><span class="rt"><b class="wrap2">Files that differ ${soon('file names: 0.43.0')}</b><ul class="files"><li><span class="mono">hosts/${h.hostId}/yards/web/config.env</span><span class="cap">changed on both sides · also changed and not saved</span></li><li><span class="mono">shared/config.env</span><span class="cap">incoming</span></li><li><span class="mono">shared/overrides/agents/lathe/settings.json</span><span class="cap">incoming</span></li></ul></span></div>
          <div class="brow">${st('info', { bare: true })}<span class="rt"><b class="wrap2">If an earlier update was interrupted</b><small>The next plan finishes it as its first step, and shows that in the plan.</small></span></div></div>`, V.adv)}`
      : `<div class="blist"><div class="brow wrapn">${st(r === 'behind' ? 'attn' : 'ok', { bare: true, label: r === 'behind' ? 'Changes waiting' : 'Up to date' })}<span class="rt"><b class="wrap2">${r === 'behind' ? '2 newer changes are waiting in the shared copy' : 'Up to date with the shared copy'}</b><small>Applying them never overwrites a change made on this host.</small></span><span class="rs">${src('host.sync.status')}${btn(ic('pull') + ' Review and apply', 'data-act="plan" data-arg="pull" data-k="rp-pull"', 'sm' + (r === 'behind' ? ' suggested' : ''))}${btn(ic('push') + ' Share', 'disabled title="Nothing to share"', 'sm')}</span></div>${S.repo === 'aside' && h.id === 'atlas' ? `<div class="brow wrapn needs soon">${st('info', { bare: true })}<span class="rt"><b class="wrap2">2 changes of this host are set aside</b><small>Kept on this host today 14:31: memory of yard web 14GiB, and one unsaved change. To use one again, change the setting.</small></span><span class="rs">${soon('resolve: 0.43.0')}</span></div>` : ''}${fetchRow}</div>`;
    const history = `<section class="group needs soon"><div class="ghead"><h2>History ${soon('history: 0.43.0')}</h2></div>
        ${div ? `${sub('Made on this host, not shared yet', 1)}<div class="blist">${OUT.map(c => commit(c, 'outgoing', 'warn')).join('')}</div>` : ''}
        ${r !== 'ok' ? `${sub('Waiting in the shared copy', 2)}<div class="blist">${IN.map(c => commit(c, 'incoming', 'acc')).join('')}</div>` : ''}
        ${sub('Applied on this host')}<div class="blist">${(S.repo === 'aside' && h.id === 'atlas' ? IN.concat(HIST) : HIST).map((c, i) => commit(c, i ? '' : 'applied')).join('')}<div class="brow compact"><span class="rt"><small>and 41 earlier changes</small></span></div></div></section>`;
    const across = `<div class="blist"><button type="button" class="brow compact" data-act="shopen" data-k="rp-all">${ic('layers')}<span class="rt"><b>Compare with the other hosts</b><small>Shared settings shows every host side by side</small></span>${ic('next', 'dim')}</button></div>`;
    return {
      body: `${head}${status}
      ${across}
      ${history}
      <section class="group">${disc('rpco', 'Repository details', `<div class="blist"><dl class="facts"><dt>Repository</dt><dd class="mono">git@git.example:config/subyard-config.git</dd><dt>Branch</dt><dd><span class="mono">main</span></dd><dt>Compared with the shared copy</dt><dd>${div ? '1 change here, 2 elsewhere' : r === 'behind' ? '2 changes waiting' : 'the same'}</dd>${V.adv ? `<dt>Working tree</dt><dd>${div ? '0 staged · 1 unstaged · 0 untracked · 0 conflicts' : 'clean'}</dd><dt>Applied to this host</dt><dd><span class="mono">${S.repo === 'aside' && h.id === 'atlas' ? '9c41e07</span> · generation 19' : '4f2a91c</span> · generation 18'}</dd>` : ''}<dt>Updates</dt><dd>only when you ask</dd></dl></div>`, V.adv)}</section>
      <section class="group"><div class="ghead"><h2>Kept in the repository for ${h.label} <span class="cap">9 settings</span></h2></div><div class="blist">${VD.settings.filter(s => s.store === 'Git').map(s => `<div class="brow compact"><span class="rt"><b>${V.adv ? `<span class="setname">${s.n}</span>` : s.desc}</b></span><span class="rs"><span class="setval">${esc(s.v)}</span>${V.adv ? `<span class="tag acc">${s.src}</span>` : ''}</span></div>`).join('')}<div class="brow compact"><span class="rt"><small>and 5 more</small></span></div></div></section>
      <section class="group"><div class="ghead"><h2>Values on this host that hide a shared one <span class="cap">1</span></h2></div><div class="blist"><div class="brow wrapn"><span class="rt"><b class="wrap2">Port for connecting to the yard</b><small>Yard web uses 2231, saved on this host. The repository has 2230 for ${h.label}.</small></span><span class="rs">${btn('Use shared value', 'data-act="plan" data-arg="unsetweb"', 'sm')}${btn('Share mine', 'data-act="plan" data-arg="togit"', 'sm')}</span></div></div></section>`
    };
  }

  /* Servers the host itself has registered: the host's list, not this desktop's navigator. */
  function regList(h) {
    const all = { juniper: ['juniper', 'dev@juniper.example', 'Ke2w…h7T', 2, 'trusted'], harbor: ['harbor', 'dev@harbor.example', 'Rm2x…p9A', 5, 'trusted', 'key'], quarry: ['quarry', 'dev@quarry.example', 'Hq3n…yK2', 6, ''], atlas: ['atlas', 'dev@atlas.example', 'Lc8v…dQ1', 4, 'trusted'], 'lab-03': ['lab-03', 'dev@lab-03.example', 'Wn5t…dR8', 3, ''] };
    const ids = h.fresh ? [] : h.id === 'atlas' ? ['juniper', 'harbor', 'quarry'] : h.id === 'local' ? ['atlas'] : ['juniper'];
    if (S.regAdded && h.id === 'atlas') ids.push('lab-03');
    return ids.map(i => all[i]);
  }
  function trustPage(h) {
    const isLocal = h.id === 'local'; const atlas = h.id === 'atlas'; const fresh = !!h.fresh;
    const more = (pop, rg, what) => (pop === 'reg' || pop === 'regkey' || pop === 'regself' ? nb : x => x)(btn(ic('more'), `data-act="pop" data-arg="${pop}" data-rg="${rg}" aria-label="More actions for ${what}" aria-haspopup="menu" data-k="rm-${rg}"`, 'sm flat icon'));
    const reg = r => `<div class="brow">${r[5] ? st('key', { bare: true, label: 'Key changed' }) : ic('host')}<span class="rt"><b>${r[0]}${r[4] ? ` <span class="tag">shares secrets</span>` : ''}${r[5] ? ' <span class="tag err">key changed</span>' : ''}</b><small><span class="mono">${r[1]}</span> · ${plural(r[3], 'yard')} as of today 09:10${V.adv ? ` · ED25519 <span class="mono">SHA256:${r[2]}</span>` : ''}${r[5] ? ' · showed a different key at the last refresh' : ''}</small></span><span class="rs">${r[5] ? `<span class="wide-only">${nb(btn('Review key…', 'data-act="plan" data-arg="regrepair" data-k="rg-repair"', 'sm'))}</span>` : ''}${more(r[5] ? 'regkey' : 'reg', r[0], r[0])}</span></div>`;
    const peer = (name, role, policy, last, state, fp, fail, hostId) => `<div class="brow">${st(state, { bare: true, label: state === 'ok' ? 'Trusted, in sync' : 'Trusted, sync failing' })}<span class="rt"><b class="wrap2">${name}${V.adv ? (hostId ? ` <span class="tag">HostID ${hostId}</span> ${soon('host match: 0.43.0')}` : ' <span class="cap">route name</span>') : ''}</b><small>${policy} · ${last}${V.adv ? ' · ' + role : ''}</small>${fail || V.adv ? `<small>${V.adv ? `Public key <span class="mono">SHA256:${fp}</span>` : ''}${fail ? `${V.adv ? ' · ' : ''}not syncing: <span class="tag err">${fail}</span>` : ''} ${soon('keys: 0.43.0')}</small>` : ''}</span><span class="rs">${btn('Sync now', 'data-act="toast" data-arg="Syncing secrets with ' + name + '…"', 'sm wide-only')}${btn(ic('more'), 'data-act="pop" data-arg="peer" aria-label="More actions for ' + name + '" aria-haspopup="menu" data-k="pm-' + name + '"', 'sm flat icon')}</span></div>`;
    const regs = regList(h); const gh = S.ghOn[h.id];
    const peers = fresh ? `<div class="brow"><span class="rt"><small>This host shares its secrets with no other host.</small></span></div>` : atlas ? peer('juniper', 'active', 'syncs by itself', 'last success today 08:40', 'ok', 'Ke2w…h7T', '', 'juniper') + peer('harbor', 'passive', 'syncs only when asked', 'last success 3 days ago · 2 failures · next try 16:00', 'attn', 'Rm7d…c1X', 'its key changed') : peer(isLocal ? 'atlas' : 'juniper', 'active', 'syncs by itself', 'last success today 08:40', 'ok', isLocal ? 'Tq4k…m2C' : 'Ke2w…h7T', '', isLocal ? 'atlas' : 'juniper');
    const secretRow = (n, what, state) => `<div class="brow compact">${ic('key')}<span class="rt"><b>${n}</b><small>${what}</small></span><span class="rs">${state}${nb(btn('Replace…', `data-act="plan" data-arg="secretrot" data-sec="${n}" data-k="sc-${n}"`, 'sm'))}</span></div>`;
    return {
      body: `<div class="phead"><h1 tabindex="-1">Keys and secrets</h1><div class="meta"><span>Which computers <b>${h.label}</b> trusts, and which secrets are stored on it. Secret values are never shown.</span></div></div>
      <section class="group"><div class="ghead"><h2>Computers this host trusts</h2></div>
        <h3 class="subh">This Veranda</h3>
        <div class="blist">${isLocal
        ? `<div class="brow">${st('ok', { bare: true, label: 'On this computer' })}<span class="rt"><b>On this computer</b><small>Veranda talks to Subyard here directly. No key is involved.</small></span><span class="rs">${src('connection store')}</span></div>`
        : `<div class="brow">${st('ok', { bare: true, label: 'Key matches' })}<span class="rt"><b class="mono">${h.dest}</b><small>The server shows the key you confirmed${V.adv ? ` · ED25519 <span class="mono">SHA256:${h.fp}</span>` : ''} · Veranda signs in with this computer’s key</small></span><span class="rs">${src('connection store')}${btn(ic('more'), 'data-act="pop" data-arg="conn" aria-label="More actions for this connection" aria-haspopup="menu" data-k="cm-conn"', 'sm flat icon')}</span></div>`}</div>
        <div class="needs soon subgrp"><div class="ghead"><h3 class="subh">Servers this host knows <span class="cap">${regs.length}</span> ${soon('host list: 0.43.0')}</h3>${soon('host changes: 0.43.0')}${nb(btn(ic('plus') + ' Add…', 'data-act="overlay" data-arg="regadd" data-k="rg-add"', 'sm'))}</div>
        <div class="blist">${V.adv ? `<div class="brow">${ic(hicon(h))}<span class="rt"><b><span class="mono">${h.hostId}</span> <span class="tag acc">this host</span></b><small>HostID of ${h.label} · ${plural(h.yards.length, 'yard')}</small></span><span class="rs">${more('regself', h.hostId, 'this host')}</span></div>` : ''}
          ${regs.map(reg).join('') || (V.adv ? '' : '<div class="brow"><span class="rt"><small>None yet. This is the host’s own list; the navigator on the left is Veranda’s.</small></span></div>')}</div></div>
        <div class="ghead"><h3 class="subh">Shares secrets with</h3>${btn('Trust a host…', 'data-act="overlay" data-arg="trustadd" data-k="tr-add"', 'sm')}</div>
        <div class="blist">${peers}
          ${V.adv ? `<div class="brow compact needs soon">${ic('key')}<span class="rt"><b>Public key of ${h.hostId}</b><small><span class="mono">SHA256:${isLocal ? 'Ke2w…h7T' : atlas ? 'Tq4k…m2C' : 'Bz6n…u4F'}</span> · other hosts recognise this host by it</small></span><span class="rs">${soon('keys: 0.43.0')}${copy('Fingerprint')}</span></div>` : ''}</div>
      </section>
      <section class="group"><div class="ghead"><h2>Secrets <span class="cap">${fresh ? 0 : 12}</span></h2>${soon('secret intake: 0.43.0')}${nb(btn(ic('plus') + ' Add…', 'data-act="overlay" data-arg="secretadd" data-k="sc-add"', 'sm'))}</div><p class="gdesc">Passwords, tokens and key files that yards on this host may use. Hosts that share secrets exchange them encrypted.</p>
        <div class="blist"><div class="brow wrapn">${ic('git')}<span class="rt"><b class="wrap2">GitHub connection</b><small>${gh ? 'Connected · App 482913 · used by yards with the GitHub environment' : 'Not connected. Yards need it for private repositories on GitHub.'}</small></span><span class="rs">${gh ? st('ok', { label: 'Connected' }) : nb(btn('Connect GitHub…', 'data-act="overlay" data-arg="github" data-k="sc-gh"', 'sm'))}</span></div>
          ${fresh ? '' : secretRow('github-app-key', 'key file · for all hosts', atlas ? st('attn', { label: 'Conflict' }) : st('ok', { label: 'In use' })) + secretRow('registry-token', 'text · for yard web', st('ok', { label: 'In use' }))}
          ${atlas ? `<div class="brow wrapn">${st('attn', { bare: true, label: 'Conflict' })}<span class="rt"><b class="wrap2">Conflict: github-app-key was changed on two hosts at once</b><small>Yards keep using the last value that was checked.</small></span><span class="rs">${src('credential.status')}${btn('Resolve…', 'data-act="overlay" data-arg="resolve" data-k="tr-resolve"', 'sm')}</span></div>` : ''}
          ${fresh ? '<div class="brow compact"><span class="rt"><small>No secrets yet.</small></span></div>' : `<div class="brow compact"><span class="rt"><small>and 10 more</small></span><span class="rs">${src('credential.list')}</span></div>`}</div></section>`
    };
  }

  function networkPage(h) {
    const ys = h.yards.map(y => y.name); const a = ys[1] || 'web', b = ys[0] || 'default', c = ys[2] || 'android';
    return {
      body: `<div class="phead"><h1 tabindex="-1">Network</h1><div class="meta"><span>What the yards of <b>${h.label}</b> may reach</span>${soon('network.status: 0.43.0')}</div></div>
      <section class="group needs soon"><div class="ghead"><h2>Separation</h2></div><div class="blist"><div class="brow"><span class="rt"><b class="wrap2">Keep yards apart from each other</b><small>Each yard reaches the internet, the yards it is linked with and the services of the host that its environments need. On and applied.</small></span><span class="rs"><button type="button" class="sw-t" role="switch" aria-checked="true" aria-label="Keep yards apart from each other" data-act="plan" data-arg="isolation" data-k="nw-iso"></button></span></div></div></section>
      <section class="group needs soon"><div class="ghead"><h2>Links <span class="cap">2</span></h2>${btn(ic('plus') + ' Link yards…', 'data-act="overlay" data-arg="linkyards" data-k="nw-link"', 'sm')}</div><div class="blist">
        <div class="brow">${ic('link')}<span class="rt"><b>${a} ⇄ ${b}</b><small>Both directions, all ports</small></span><span class="rs">${btn('Unlink', 'data-act="plan" data-arg="unlink"', 'sm')}</span></div>
        <div class="brow">${ic('link')}<span class="rt"><b>${c} → ${a} <span class="tag">port 5432</span></b><small>${c} may connect to that port of ${a} only</small></span><span class="rs">${btn('Unlink', 'data-act="plan" data-arg="unlink"', 'sm')}</span></div></div></section>
      <section class="group"><div class="blist"><div class="brow wrapn">${st('info', { bare: true })}<span class="rt"><b class="wrap2">Changes restart the yards they touch</b><small>Applying a change briefly restarts the running yards it affects and closes their connections. The plan lists them before you confirm.</small></span><span class="rs">${btn('Apply again…', 'data-act="plan" data-arg="netrec"', 'sm')}</span></div></div></section>`
    };
  }

  /* ---------- first-run assistant: one question per screen, no command on any of them ---------- */
  const FR_STEPS = ['Where', 'Install', 'Check', 'Create', 'Connect'];
  const FR_AT = { where: 0, install: 1, installing: 1, server: 1, skeygen: 1, skey: 1, sinstall: 1, sinstalling: 1, check: 2, checkfail: 2, create: 3, creating: 3, restart: 3, restarting: 3, connecting: 4, done: 4 };
  const FR_SCENE = { where: 'first-run', install: 'fr-install', installing: 'fr-install', server: 'fr-server', skeygen: 'fr-server-nokey', skey: 'fr-server-key', sinstall: 'fr-server-install', sinstalling: 'fr-server-install', check: 'fr-check', checkfail: 'fr-check-fail', create: 'fr-create', creating: 'fr-create', restart: 'fr-restart', restarting: 'fr-restart', connecting: 'fr-connect', done: 'fr-done' };
  const SRV = 'cedar.example';
  const frSrv = () => S.frPath === 'server';
  /* Steps that pass by themselves, and where each one leads. */
  function frNextOf(step) {
    if (step === 'installing' || step === 'sinstalling') return 'check';
    if (step === 'check') return 'create';
    if (step === 'creating') return frSrv() ? 'connecting' : 'restart';
    if (step === 'restarting') return 'connecting';
    if (step === 'connecting') return 'done';
    return '';
  }
  function frKick() {
    const n = S.page === 'setup' ? frNextOf(S.fr) : ''; if (!n) return;
    later(() => frGo(n), 1700);
  }
  function frGo(step) { dropPending(); S.fr = step; S.overlay = null; S.pop = null; S.toast = null; S.id = sceneFor(); render(); frKick(); }
  /* What an installation changes, from the installer’s own check. */
  function installList(where, update) {
    return `<div class="needs soon"><h3>This will ${soon('installer: 0.43.0')}</h3><div class="blist"><ul class="cons"><li>${update ? 'replace Subyard 0.42.1 with Subyard 0.43.1' : 'add the Subyard program'} for your user on ${where};</li><li>${update ? 'bring the saved settings of its yards up to date' : 'make it available to Veranda and to your apps'};</li><li>change nothing else on ${where}.</li></ul></div>
      ${update ? '' : `<h3 style="margin-top:12px">Also needed and missing there</h3><div class="blist"><ul class="cons"><li>one small helper program (jq). It is added when the first yard is created.</li></ul></div>`}</div>`;
  }
  const installLines = (phase, where) => lines(phase === 'done'
    ? [['ok', 'Downloaded Subyard 0.43.1'], ['ok', 'Download verified'], ['ok', `Installed on ${where}`]]
    : [['ok', 'Downloaded Subyard 0.43.1'], ['busy', 'Verifying the download'], ['wait', `Installing on ${where}`]]);
  function setupPage() {
    const at = FR_AT[S.fr] || 0; const srv = frSrv(); const where = srv ? SRV : 'this computer';
    const canClose = hosts().some(h => h.status === 'ok');
    const prog = `<ol class="prog" aria-label="Step ${at + 1} of 5">${FR_STEPS.map((t, i) => `<li class="${i === at ? 'cur' : i < at ? 'done' : ''}"${i === at ? ' aria-current="step"' : ''}>${t}</li>`).join('')}</ol>`;
    const to = (label, step, cls, extra) => btn(label, `data-act="fr" data-arg="${step}" data-k="fr-${step}"${extra || ''}`, cls || '');
    const foot = (...b) => `<div class="sfootb">${b.join('')}</div>`;
    const herdr = !!S.frApps.herdr;
    let h1 = '', p = '', body = '', big = '', mark = '';
    switch (S.fr) {
      case 'install':
        h1 = 'Install Subyard on this computer'; p = 'Subyard is the program that runs your yards.';
        body = installList('this computer') + foot(to('Back', 'where'), to('Install', 'installing', 'suggested', ' data-af')); break;
      case 'installing': case 'sinstalling':
        h1 = 'Installing Subyard…'; p = srv ? `On ${SRV}.` : 'On this computer.'; body = installLines('run', where); break;
      case 'server':
        h1 = 'Which server?'; p = 'Type the address you use to reach it. Your provider shows it on the page of the server.';
        body = `<div class="blist"><div class="erow"><label for="fr-dest">Server address</label><input id="fr-dest" data-k="fr-dest" data-af type="text" value="dev@${SRV}" placeholder="user@server.example" autocomplete="off" spellcheck="false"></div></div>
          <p class="cap">Veranda signs in with this computer’s key and never sees a password or the private part of the key.</p>` + foot(to('Back', 'where'), to('Continue', 'skeygen', 'suggested')); break;
      case 'skeygen':
        h1 = 'A key for this computer'; p = 'Servers recognise this computer by a key instead of a password.';
        body = keygenBlock() + foot(to('Back', 'server'), to('Continue', 'skey', 'suggested', S.keymade ? '' : ' disabled')); break;
      case 'skey':
        h1 = 'Confirm this server’s key'; p = `This is the first connection to ${SRV}. Compare the fingerprint with the one your provider shows for it.`;
        body = `<div class="blist"><div class="brow"><span class="rt"><small>Key fingerprint (ED25519)</small><span class="fp">SHA256:Jt6r Pm2X c8Qe Uv5b Zn1L hS7d Ky3A oF9g Tb4C iR0M w4N</span></span><span class="rs">${copy('Fingerprint')}</span></div>${fpWhere()}</div>` + foot(to('Back', 'skeygen', '', ' data-af'), to('Confirm and continue', 'sinstall', 'suggested')); break;
      case 'sinstall':
        h1 = 'This server has no Subyard. Install it?'; p = `Veranda signed in to ${SRV} and did not find Subyard there.`;
        body = installList(SRV) + `<p class="cap">Installing needs no administrator rights. Creating the yard afterwards can ask for the administrator password of ${SRV}.</p>` + foot(to('Back', 'skey'), to('Install', 'sinstalling', 'suggested', ' data-af')); break;
      case 'check':
        h1 = `Checking ${where}`; p = 'This takes a moment. Nothing is changed.'; mark = '+host check: 0.43.0';
        body = `<div class="needs soon">${lines([['ok', 'Subyard 0.43.1 is installed'], ['ok', 'The system is supported', 'Debian 13'], ['busy', 'Enough room for yards'], ['wait', 'Yards can be created here']])}</div>`; break;
      case 'checkfail':
        h1 = `Checking ${where}`; p = 'One thing has to be put right before a yard can be created.'; mark = '+host check: 0.43.0';
        body = `<div class="needs soon">${lines([['ok', 'Subyard 0.43.1 is installed'], ['ok', 'The system is supported', 'Debian 13'], ['attn', 'Not enough free disk space', `6 GB are free on ${where}. A first yard needs more room. Free some space, then check again.`, to('Check again', 'check', 'sm suggested', ' data-af')]])}</div>`; break;
      case 'create':
        h1 = 'Create your first yard'; p = 'Veranda looked for apps on this computer. What it found is turned on for the yard. You can change this later in the yard’s Apps section.';
        body = `<div><h3>Apps</h3><div class="blist">
            <div class="brow"><span class="appic" aria-hidden="true">H</span><span class="rt"><b>Herdr</b><small>Found on this computer</small></span><span class="rs">${sw(herdr, 'Turn on Herdr in the yard', 'data-act="frapp" data-arg="herdr" data-k="fr-herdr"')}</span></div>
            <div class="brow"><span class="appic" aria-hidden="true">O</span><span class="rt"><b>Orca</b><small>Not found on this computer</small></span><span class="rs">${btn('Get Orca', 'data-act="getapp" data-arg="orca" data-k="fr-orca"', 'sm')}</span></div>
            <div class="brow"><span class="appic" aria-hidden="true">${ic('code')}</span><span class="rt"><b>VS Code</b><small>Found on this computer · nothing to turn on in the yard</small></span></div></div></div>
          <div><h3>Coding tools</h3><div class="blist">${VD.tools.map(t => `<div class="brow compact"><span class="rt"><b>${t.name}</b></span><span class="rs">${sw(S.frTools[t.id], `Turn on ${t.name} in the yard`, `data-act="frtool" data-arg="${t.id}" data-k="fr-t-${t.id}"`)}</span></div>`).join('')}</div></div>`
          + foot(btn('Create', 'data-act="plan" data-arg="firstyard" data-k="fr-create" data-af', 'suggested')); break;
      case 'creating':
        h1 = 'Creating your first yard…'; p = `On ${where}. This can take a few minutes.`;
        body = lines([['ok', 'Yard system set up'], ['busy', 'Creating yard default'], ['wait', herdr ? 'Turning on Herdr and the coding tools' : 'Turning on the coding tools']]); break;
      case 'restart':
        h1 = 'Restart this computer to finish setting up'; p = 'Your account was given the right to manage yards. It takes effect after a restart. Veranda opens here again and continues.'; mark = '+restart needed: 0.43.0';
        big = `<span class="big">${ic('refresh')}</span>`;
        body = foot(btn('Later', 'data-act="toast" data-arg="Setup continues after the next restart." data-k="fr-later"'), to('Restart now', 'restarting', 'suggested', ' data-af')); break;
      case 'restarting':
        h1 = 'Restarting…'; p = 'Veranda continues after you log in.'; big = `<span class="big">${ic('s-busy', 'spin')}</span>`; break;
      case 'connecting':
        h1 = herdr ? 'Connecting Herdr…' : 'Finishing…'; p = herdr ? 'Adding yard default to Herdr on this computer.' : 'Reading the new yard.'; mark = herdr ? '+app link: 0.43.0' : '';
        big = `<span class="big">${ic('s-busy', 'spin')}</span>`; break;
      case 'done':
        big = `<span class="big ok">${ic('s-ok')}</span>`; mark = herdr ? '+app link: 0.43.0' : '';
        h1 = herdr ? 'Your yard is in Herdr.' : 'Your yard is ready.';
        p = herdr ? `Yard default on ${where} is listed in Herdr as “${srv ? 'cedar' : 'juniper'}-default”. It has no projects yet.` : 'No app is connected to it yet. Connect one in the yard’s Apps section.';
        body = foot(btn('Add a project', 'data-act="frfinish" data-arg="project" data-k="fr-addp"'), herdr ? btn('Open Herdr', 'data-act="frfinish" data-arg="herdr" data-k="fr-open" data-af', 'suggested') : btn('Open Apps', 'data-act="frfinish" data-arg="apps" data-k="fr-open" data-af', 'suggested'))
          + `<p class="center"><button type="button" class="lnk" data-act="frfinish" data-arg="apps" data-k="fr-show">Show the yard in Veranda</button></p>`; break;
      default:
        h1 = 'Where should your yards run?'; p = 'A yard is a separate workspace for your projects and coding tools. You can add another place later.';
        body = `<div class="blist"><button type="button" class="brow choice" data-act="fr" data-arg="install" data-path="local" data-k="fr-local">${ic('computer')}<span class="rt"><b>This computer</b><small>Veranda installs Subyard here. Needs GNU/Linux.</small></span>${ic('next', 'dim')}</button>
          <button type="button" class="brow choice" data-act="fr" data-arg="server" data-path="server" data-k="fr-srv">${ic('host')}<span class="rt"><b>A server</b><small>A machine you reach over the network. Veranda installs Subyard there.</small></span>${ic('next', 'dim')}</button></div>
          ${support('fr', 'Subyard was not found on this computer · Veranda 0.1.0', '<span class="mono">transport_unavailable</span> · needs Yard RPC contract revision 7')}`;
    }
    return `<main class="content setup"><div class="hb">${canClose ? btn(ic('close'), 'data-nav="hosts" aria-label="Close setup" title="Close setup" data-k="fr-close"', 'flat icon') : '<span class="hpad34"></span>'}<div class="hb-title"><span>Set up Subyard</span></div>
      ${btn(ic('menu'), 'data-act="pop" data-arg="menu" aria-label="Main menu" aria-haspopup="menu" data-k="sb-menu"', 'flat icon')}<span class="wclose" aria-hidden="true">${ic('close')}</span></div>
      ${prog}<div class="scroll"><div class="clamp setupcol"><div class="shead${mc(mark)}">${big}<h1 tabindex="-1">${h1}</h1><p>${p}${mark ? ' ' + mk(mark) : ''}</p></div>${body}</div></div></main>`;
  }

  /* ---------- content frame ---------- */
  function opbar() {
    if (!S.op) return '';
    const f = findYard(S.opY || WEB); const where = `${f.y.name} on ${f.h.label}`;
    const verb = S.opVerb || 'Stop';
    const title = S.opTitle || `${verb === 'Stop' ? 'Stopping' : 'Starting'} ${where}…`;
    if (S.op === 'run') return `<div class="opbar" role="status">${ic('s-busy', 'spin')}<p><b>${S.cancel ? 'Cancelling: ' : ''}${title}</b><small>${S.cancel ? 'Waiting for the answer of the host. The operation may still complete.' : 'Running for 0:08 · the host reports when it finishes'}</small></p>${btn('Details', 'data-act="overlay" data-arg="oprun" data-k="ob-details"', 'sm')}${btn('Cancel', 'data-act="opcancel" data-k="ob-cancel"' + (S.cancel ? ' disabled' : ''), 'sm')}</div>`;
    if (S.op === 'fail') return `<div class="opbar err" role="status">${st('error', { bare: true })}<p><b>${verb} ${f.y.name} failed</b><small>The yard is still running. Nothing was retried.</small></p>${btn('Details', 'data-act="overlay" data-arg="opfail" data-k="ob-details"', 'sm')}${btn('Dismiss', 'data-act="opdismiss"', 'sm flat')}</div>`;
    if (S.op === 'unknown') return `<div class="opbar warn" role="status">${st('unknown', { bare: true })}<p><b>${verb} ${f.y.name}: outcome unknown</b><small>Not retried. Refresh to see the current state.</small></p>${btn('Details', 'data-act="overlay" data-arg="opunknown" data-k="ob-details"', 'sm')}${btn('Refresh state', 'data-act="unkrefresh" data-k="ob-refresh"', 'sm suggested')}</div>`;
    return `<div class="opbar" role="status">${st('ok', { bare: true, label: 'Done' })}<p><b>${S.opDone || 'Done'}</b></p>${btn('Dismiss', 'data-act="opdismiss"', 'sm flat')}</div>`;
  }
  function content() {
    if (S.page === 'setup') return setupPage();
    const pg = (P[S.page] || P.hosts)();
    const back = btn(ic('back'), 'data-act="back" aria-label="Back to the navigator" data-k="nv-back"', 'flat icon narrow-only');
    const tab = (t, k) => `<button type="button" class="tab" role="tab" data-tab="${t.id}" aria-selected="${S.tab === t.id}" data-k="${k}-${t.id}"${k === 'tb' && t.short ? ` aria-label="${t.t}"` : ''}>${ic(t.i)}<span>${k === 'tb' && t.short ? t.short : t.t}</span>${t.mark ? st(t.mark, { bare: true, label: t.mt || 'Needs attention' }) : ''}</button>`;
    return `<main class="content"><div class="hb">${back}<div class="hb-title"><span>${pg.title}</span>${pg.sub ? `<small>${pg.sub}</small>` : ''}</div>
      ${btn(ic('refresh'), 'data-act="toast" data-arg="Refreshed" aria-label="Refresh" title="Refresh (F5)" data-k="hb-refresh"', 'flat icon')}${pg.menu ? btn(ic('more'), `data-act="pop" data-arg="${pg.menu}" aria-label="More actions" aria-haspopup="menu" data-k="hb-more"`, 'flat icon') : ''}<span class="wclose" aria-hidden="true">${ic('close')}</span></div>
      ${pg.tabs ? `<div class="tabs" role="tablist" aria-label="Sections of ${esc(pg.title)}">${pg.tabs.map(t => tab(t, 'tab')).join('')}</div>` : ''}
      ${pg.banner || ''}<div class="scroll"><div class="clamp">${pg.body}</div></div>${pg.bottom || ''}${opbar()}
      ${pg.tabs ? `<div class="tabbar" role="tablist" aria-label="Sections of ${esc(pg.title)}">${pg.tabs.map(t => tab(t, 'tb')).join('')}</div>` : ''}</main>`;
  }

  /* ---------- plans and dialogs ---------- */
  const FP_HERE = 'SHA256:Ns4d Qw8Z e1Rb Yk6m Hc3V tA9p Lu2J xG7f Oi5D rE0T m8B';
  function planDef() {
    const su = S.page === 'setup';
    const f = findYard(S.opY && !['appon', 'appoff', 'apprepair', 'appstartsvc', 'appremove', 'allowkey', 'tool', 'addproject'].includes(S.plan) ? S.opY : S.y); const sc = scope(); const ph = su ? findHost('local') : findHost(S.h);
    const cur = curSettings().find(s => s.n === S.set) || {};
    const nv = S.newval || '2240';
    const ys = ph.yards.map(y => y.name); const ya = ys[1] || 'web', yb = ys[0] || 'default';
    const yn = f.y.name, key = f.key, yid = `${f.h.hostId}/${yn}`;
    const a = appById(S.appId), N = a.name, aid = a.id;
    const tl = toolsOf(key).find(t => t.id === S.toolId) || toolsOf(key)[0];
    const ap = S.apv || { mode: 'git', name: 'tide-charts', url: 'git@git.example:tidewatch/tide-charts.git' };
    const sec = S.sec || { name: 'npm-token', kind: 'value' };
    const srv = frSrv(), where = srv ? SRV : 'this computer', herdr = !!S.frApps.herdr;
    const frTools = VD.tools.filter(t => S.frTools[t.id]).map(t => t.name);
    const sdesc = cur.desc ? `“${cur.desc}”` : S.set;
    const D = {
      stop: { title: `Stop yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime', 'shared-workload'], undo: 'yes, start it again', cons: ['Stops every process in the yard. Open sessions in it end.', 'Projects and their files stay in place.'], steps: [['power', yid, 'running', 'stopped', 'captured instance configuration and owner context', 'instance stopped before desired power commit']], ok: 'Stop yard', run: true },
      set: { title: `Change ${sdesc} for ${sc.name}?`, from: sc.h.label, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: [`Saves the new value for ${sc.name}. Takes effect ${WHEN[cur.applies] || 'at once'}.`], steps: [['config.write', `${sc.name}/${S.set}`, cur.v || '', nv, 'setting still matches the reviewed value', 'read the persistent target and compare the approved content fingerprint']], ok: 'Save change', done: `${cur.desc || S.set} saved for ${sc.name}` },
      unset: { title: `Reset ${sdesc} for ${sc.name}?`, from: sc.h.label, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: [S.set === 'SSH_PORT' && sc.yard ? 'Removes the value saved for yard web. The yard then uses 2230 from the shared settings of atlas.example.' : `Remove the value saved for ${sc.name}. The next source in the chain then applies.`], steps: [['config.write', `${sc.name}/${S.set}`, cur.v || '', 'unset', 'setting still matches the reviewed value', 'read the persistent target and compare the approved content fingerprint']], ok: 'Reset value', done: `${cur.desc || S.set} reset for ${sc.name}` },
      unsetweb: { title: 'Use the shared connection port for yard web?', from: ph.label, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: ['Removes the value saved for yard web. The yard then uses 2230 from the shared settings of atlas.example.'], steps: [['config.write', 'web/SSH_PORT', '2231', 'unset', 'setting still matches the reviewed value', 'read the persistent target and compare the approved content fingerprint']], ok: 'Use shared value', done: 'Yard web now uses 2230 from the shared settings' },
      togit: { title: 'Share the connection port of yard web?', from: ph.label, tags: ['bounded-write', 'reversible', 'external-system'], ch: 'another service: the Git server', cons: ['Saves port 2231 of yard web in the shared settings and sends it to the Git server.', 'Works only while this host has no changes of its own waiting. The shared copy is looked at once more before the change.'], steps: [['config.write', 'git/hosts/atlas/yards/web/SSH_PORT', '2230', '2231', 'checkout clean and at upstream', 'read the persistent target and compare the approved content fingerprint'], ['config.push', 'origin/main', '4f2a91c', 'one new commit', 'upstream did not move', 'remote head equals the pushed commit']], ok: 'Save and share', done: 'The connection port of web is saved and shared' },
      takeshared: { title: `Take the shared version on ${ph.label}?`, from: ph.label, tags: ['bounded-write', 'reversible', 'local-metadata'], undo: 'not by itself; your change is kept', cons: ['Sets aside 1 saved change and 1 unsaved change of this host, in a copy on this host.', 'Brings this host to the shared settings of today 08:51: 2 changes made on other hosts.', 'Memory of yard web becomes 16GiB. The value set aside is 14GiB.', 'Nothing is sent to the Git server.'], steps: [['sync.keep', 'copy on this host', '1 commit, 1 unsaved change', 'kept', 'exact local state as reviewed', 'the copy can be read back'], ['sync.checkout', 'checkout main', 'e5d20aa', '9c41e07', 'the copy is complete, upstream did not move', 'checkout HEAD equals the fetched upstream'], ['sync.cache', 'Git settings cache', 'generation 18', 'generation 19', 'candidate passes source validation', 'approved content is in place']], ok: 'Take the shared version', mark: '+resolve: 0.43.0', end: () => { S.repo = 'aside'; }, done: `${ph.label} has the shared version; its own change is set aside` },
      pull: { title: `Apply 2 shared changes on ${ph.label}?`, from: ph.label, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: ['Brings this host from the shared settings of 21 Dec to those of today 08:51.', '3 values change. Values saved on this host itself keep precedence.', 'Tightens the access rights of the settings folder.'], steps: [['sync.checkout', 'checkout main', '4f2a91c', '9c41e07', 'clean checkout, exact upstream, fast-forward only', 'checkout HEAD equals the fetched upstream'], ['sync.cache', 'Git settings cache', 'generation 18', 'generation 19', 'candidate passes source validation', 'native rebuild proves the approved content and ownership are converged']], ok: 'Apply changes', done: `${ph.label} has the shared settings of today 08:51` },
      repoconnect: { title: 'Connect the repository on this computer?', from: 'This computer', tags: ['bounded-write', 'reversible', 'local-metadata', 'external-system'], ch: 'saved settings of this computer', cons: ['Copies the repository git@git.example:config/subyard-config.git to this computer.', 'Registers this computer in it as “juniper” and applies its part of the settings.'], steps: [['sync.connect', 'checkout', 'absent', 'clone at origin/main', 'empty destination, credential-free URL', 'registered path points at the validated checkout'], ['sync.cache', 'Git settings cache', 'absent', 'generation 1', 'candidate passes source validation', 'native rebuild proves the approved content and ownership are converged']], ok: 'Connect', done: 'Repository connected on this computer' },
      untrust: { title: `Stop sharing secrets with harbor on ${ph.label}?`, from: ph.label, tags: ['mutation', 'irreversible', 'trust', 'access', 'security'], cons: ['From now on harbor no longer receives the secrets of this host.', 'Secrets harbor has already received stay known to it. Replace them where they come from.', `Asks harbor to stop trusting ${ph.label}.`, 'To do next on juniper, which also shares secrets with harbor.'], steps: [['trust.retire', `${ph.hostId}/peers/harbor`, 'trusted, passive', 'retired', 'ledger unchanged since review', 'peer no longer listed as a recipient'], ['ledger.successors', `${ph.hostId}/shared ledger`, '12 records, 3 recipients', '12 records, 2 recipients', 'signing identity available', 'every head verifies without the retired recipient']], ok: 'Revoke trust', danger: true, defNo: true, done: `Trust in harbor revoked on ${ph.label}. Do it on juniper too.` },
      trustadd: { title: `Share secrets between ${ph.label} and quarry?`, from: ph.label, tags: ['mutation', 'reversible', 'trust', 'access'], cons: ['The two hosts exchange the public parts of their keys. No private key leaves either host.', `${ph.label} and quarry then keep their secrets in step, encrypted, without being asked.`], steps: [['trust.exchange', `${ph.hostId}/peers/quarry`, 'absent', 'trusted, active, automatic', 'route to quarry answers', 'both sides list each other as recipients']], ok: 'Trust host', done: `${ph.label} and quarry now trust each other` },
      regadd: { title: `Add lab-03 to the servers ${ph.label} knows?`, from: ph.label, tags: ['bounded-write', 'reversible', 'local-metadata', 'trust'], fp: [['Key shown by dev@lab-03.example', 'SHA256:Wn5t Kc8e Jr2A mY6q Lb0D sG7x Pu3H vZ9f Oi4C eT1M dR8']], fpNote: 'Compare it with the key your provider shows for lab-03 before you confirm.', cons: [`${ph.label} remembers this key for lab-03.`, 'Remember lab-03 and its 3 yards (default, web, android).', 'Nothing changes on lab-03.'], steps: [['host.add', `${ph.hostId}/hosts/lab-03`, 'absent', 'registered, key pinned', 'the endpoint answers as HostID lab-03', 'the stored pin equals the reviewed fingerprint']], ok: 'Confirm key and add', done: `lab-03 is now known to ${ph.label}`, defNo: true, fpMark: '+host changes: 0.43.0', mark: '+host changes: 0.43.0' },
      regrepair: { title: `Replace the key ${ph.label} remembers for harbor?`, from: ph.label, tags: ['mutation', 'reversible', 'trust', 'security'], fp: [['Remembered on ' + ph.label, 'SHA256:Rm2x Hd4K w8Pe Jc1S nV6y Tb3Z qL9u Fo5G iA7M xE0r p9A'], ['Shown by dev@harbor.example now', 'SHA256:Gs7f Hd4K u2Nb Jc1S aW5q Tb3Z eY8k Fo5G mC4T xE0r v3L']], fpNote: 'A changed key is expected after harbor was reinstalled. Otherwise do not accept it.', cons: ['Replaces the key remembered for harbor.', 'The server keeps its name, harbor. Its list of yards is read again with the new key.'], steps: [['host.repair', `${ph.hostId}/hosts/harbor`, 'key changed, cache stale', 'registered, new key pinned', 'the endpoint still answers as HostID harbor', 'the stored pin equals the reviewed fingerprint']], ok: 'Replace key', done: `New key remembered for harbor on ${ph.label}`, defNo: true, danger: true, fpMark: '+host changes: 0.43.0', mark: '+host changes: 0.43.0' },
      regremove: { title: `Remove ${S.rg} from the servers ${ph.label} knows?`, from: ph.label, tags: ['mutation', 'reversible', 'local-metadata', 'trust'], cons: [`Reads the yards of ${S.rg} once more first. The plan is refused while projects on ${ph.label} still use it.`, `Removes what ${ph.label} remembers about ${S.rg}: its address, key and list of yards.`, `Nothing changes on ${S.rg}.`], steps: [['host.remove', `${ph.hostId}/hosts/${S.rg}`, 'registered', 'absent', 'fresh inventory, no live project references', 'connection, pin, cache and routing are gone']], ok: 'Remove', done: `${S.rg} is no longer known to ${ph.label}`, defNo: true },
      regrename: { title: `Rename ${ph.hostId} to ${ph.hostId}-eu?`, from: ph.label, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: ['Moves the settings of this host in the shared settings to the new name. The move is saved on this host and not shared yet.', 'Yard names, addresses and running yards stay as they are.', 'Servers that know this host pick up the new name at their next refresh.'], steps: [['host.rename', ph.hostId, ph.hostId, ph.hostId + '-eu', `checkout clean, no host ${ph.hostId}-eu registered`, 'every tracked setting moved with content and modes']], ok: 'Rename', done: 'Host renamed. The new name shows after the next refresh.' },
      findfix: { title: `Start web preview in yard ${yn} again?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime'], cons: ['Starts web preview in the yard.', 'Projects and running sessions are not affected.'], steps: [['web-preview.up', yid, 'down', 'running', 'yard running', 'the finding is gone']], ok: 'Start web preview', done: `Web preview is running in yard ${yn}` },
      provision: { title: `Set up android in yard ${yn}?`, from: f.h.label, tags: ['mutation', 'recreatable', 'yard-runtime'], root: 'maybe', rootFor: `set up android in yard ${yn}`, cons: ['Prepares the yard for the android environment.', 'Installs the tools of that environment in the yard.'], steps: [['init', yid, 'changes required', 'converged', 'yard running, selection unchanged', 'profile check returns converged'], ['provision.android', yid, 'changes required', 'current', 'init step succeeded', 'profile check returns converged']], ok: 'Set up', done: `android is ready in ${yn}` },
      profsel: { title: `Change the environments of yard ${yn}?`, from: f.h.label, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: ['Turns single environments on or off for this yard. Choices made for the host or for all hosts stay in force.', 'Setting an environment up is a separate step.'], steps: VD.profiles.filter(p => !!p.sel !== (S.draft || VD.profiles.filter(x => x.sel).map(x => x.n)).includes(p.n)).map(p => [p.sel ? 'profile.disable' : 'profile.enable', `${yn}/${p.n}`, p.sel ? 'on' : 'off', p.sel ? 'off' : 'on', 'selection still matches the reviewed value', 'the host reports the new selection']), ok: 'Save change', done: `Environments saved for ${yn}` },
      isolation: { title: `Stop keeping yards apart on ${ph.label}?`, from: ph.label, tags: ['mutation', 'reversible', 'host-network', 'security'], root: 'yes', rootFor: 'change the network of the yards', cons: ['Yards on this host will reach each other and LAN addresses again.', `Briefly restart the running yards (${ys.slice(0, 3).join(', ')}) while applying their network settings; their connections close.`], steps: [['network.policy', `${ph.hostId} network policy`, 'isolation on', 'isolation off', 'captured native policy, registered yard set, ownership and address claims remain valid', 'read the saved policy and prove its desired and applied revisions agree'], [`network.restart.${ya}`, `registered local yard ${ya}`, 'captured pending native restart', 'running with approved network policy', 'policy saved', 'original running state is restored']], ok: 'Turn separation off', danger: true, defNo: true, done: `Yards on ${ph.label} are no longer kept apart` },
      unlink: { title: `Unlink ${ya} and ${yb}?`, from: ph.label, tags: ['mutation', 'reversible', 'host-network'], cons: [`${ya} and ${yb} will no longer reach each other.`, 'Briefly restart both yards; their connections close.'], steps: [['network.policy', `${ph.hostId} network policy`, `link ${ya} ⇄ ${yb}`, 'no link', 'captured native policy remains valid', 'read the saved policy and prove its desired and applied revisions agree']], ok: 'Unlink', done: 'Link removed' },
      link: { title: `Link docs and ${ya}?`, from: ph.label, tags: ['mutation', 'reversible', 'host-network'], cons: [`docs may connect to port 5432 of ${ya}.`, 'Briefly restart both yards; their connections close.'], steps: [['network.policy', `${ph.hostId} network policy`, 'no pair', `docs → ${ya} tcp/5432`, 'captured native policy remains valid', 'read the saved policy and prove its desired and applied revisions agree']], ok: 'Link yards', done: `docs can reach port 5432 of ${ya}` },
      netrec: { title: `Apply the network settings on ${ph.label} again?`, from: ph.label, tags: ['mutation', 'reversible', 'host-network'], cons: ['Nothing to change: the saved network settings are already applied.'], steps: [['network.policy', `${ph.hostId} network policy`, 'converged', 'converged', 'captured native policy remains valid', 'desired and applied revisions agree']], ok: 'Apply', done: 'The network settings are applied', skip: true },
      createyard: { title: `Create yard sandbox on ${ph.label}?`, from: ph.label, tags: ['mutation', 'recreatable', 'host-incus', 'yard-runtime'], undo: 'yes, remove the yard', root: 'yes', rootFor: 'create yard sandbox', cons: ['Create a container yard named sandbox from the preset “default”.', 'Gives it the next free connection port on the host.', 'Turn on Herdr, Lathe and Plumb in it.'], steps: [['init', `${ph.hostId}/sandbox`, 'absent', 'initialized, running', 'name is free, preset validated', 'yard answers over SSH']], ok: 'Create yard', work: `Creating yard sandbox on ${ph.label}…`, done: `Yard sandbox created on ${ph.label}` },
      reconcile: { title: `Apply settings to yard ${yn}?`, from: f.h.label, tags: ['mutation', 'recreatable', 'yard-runtime'], root: 'maybe', rootFor: `apply settings to yard ${yn}`, cons: ['Applies the 2 settings that wait: “Processor cores” and the environments of the yard.'], steps: [['init', yid, 'changes required', 'converged', 'yard running', 'recorded inputs equal desired settings']], ok: 'Apply settings', work: `Applying settings to ${yn}…`, done: `Settings applied to ${yn}` },

      /* apps and coding tools: resource verbs and integrations that the host plans */
      appon: { title: `Turn ${N} on in yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime'], undo: 'yes, turn it off again', root: aid === 'orca' ? 'maybe' : '', rootFor: `turn ${N} on in yard ${yn}`, rootSteps: [`open port ${a.port} for Orca`], cons: [`Adds ${N} to the yard, installs it and starts it.`, `${N} keeps running in the yard when you log out.`].concat(aid === 'orca' ? [`Orca becomes reachable on port ${a.port} of ${placeOf(f.h)}.`] : []), steps: [['init', yid, 'without ' + aid, 'with ' + aid, 'yard running', 'recorded inputs equal desired settings'], [aid + '.up', yid, 'absent', 'installed, running', 'init step succeeded', 'the service answers']], ok: `Turn ${N} on`, work: `Setting up ${N} in ${yn} on ${f.h.label}…`, begin: () => { S.appMsg = ''; setApp(key, aid, 'working'); }, end: () => setApp(key, aid, 'ready'), done: `${N} is ready in yard ${yn}` },
      appoff: { title: `Turn ${N} off in yard ${yn}?`, from: f.h.label, tags: ['destruction', 'recreatable', 'yard-runtime'], undo: 'you can turn it on again; sessions that end are not restored', cons: [aid === 'herdr' ? 'Ends the sessions running in Herdr in this yard.' : 'Stops every agent session that Orca runs in this yard.', `${N} stays installed in the yard. Projects and their files stay in place.`], steps: [[aid + '.down', yid, 'running', 'stopped', 'no other operation is running', 'the service no longer answers']], ok: `Turn ${N} off`, danger: true, defNo: true, work: `Turning ${N} off in ${yn}…`, end: () => setApp(key, aid, 'off'), done: `${N} is off in yard ${yn}` },
      apprepair: { title: `Repair ${N} in yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime'], root: '', rootFor: `repair ${N} in yard ${yn}`, cons: [`Makes ${N} keep running when nobody is logged in to the yard.`], steps: [[aid + '.up', yid, 'stops at logout', 'stays running', 'yard running', 'the finding is gone']], ok: 'Repair', work: `Repairing ${N} in ${yn}…`, end: () => setApp(key, aid, 'connected'), done: `${N} stays running in yard ${yn}` },
      appstartsvc: { title: `Start ${N} in yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime'], cons: [`Starts ${N} in the yard.`], steps: [[aid + '.up', yid, 'down', 'running', 'yard running', 'the service answers']], ok: 'Start ' + N, work: `Starting ${N} in ${yn}…`, end: () => setApp(key, aid, 'connected'), done: `${N} is running in yard ${yn}` },
      appremove: { title: `Remove ${N} from yard ${yn}?`, from: f.h.label, tags: ['destruction', 'recreatable', 'yard-runtime'], undo: 'you can turn it on again; it is then installed anew', cons: [`Ends its sessions and removes ${N} from this yard.`, 'Projects and their files stay in place.'], steps: [[aid + (aid === 'orca' ? '.remove' : '.down'), yid, 'installed', 'absent', 'no other operation is running', 'the yard no longer lists it']], ok: `Remove ${N}`, danger: true, defNo: true, work: `Removing ${N} from ${yn}…`, end: () => setApp(key, aid, 'off'), done: `${N} is removed from yard ${yn}` },
      allowkey: { title: `Allow this computer to open yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'access', 'security'], undo: 'yes, take the key out again', ch: 'this yard', mark: '+key grant: 0.43.0', fpTitle: 'Key of this computer', fp: [['Public part, made on this computer', FP_HERE]], fpNote: 'Only this public part is sent. The private part stays on this computer.', cons: [`Adds this computer’s public key to yard ${yn} on ${f.h.label}.`, `Apps on this computer can then open the yard through ${f.h.label}.`], steps: [['access.add', yid, 'key unknown', 'key accepted', 'the fingerprint equals the reviewed one', 'the yard lists the key']], ok: 'Allow this computer', work: 'Allowing this computer…', end: () => { S.kauth = Object.assign({}, S.kauth, { [key]: true }); if (appRaw(key, 'code') === 'nokey') setApp(key, 'code', 'ok'); }, done: `Yard ${yn} accepts this computer’s key` },
      tool: { title: `Turn ${tl.name} ${tl.on ? 'off' : 'on'} in yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime'], cons: tl.on ? [`${tl.name} is no longer set up in this yard.`] : [`Sets up ${tl.name} for the developer user of this yard.`, 'It asks you to sign in the first time you start it in your app.'], steps: [['integration.' + (tl.on ? 'disable' : 'enable'), `${yid}/${tl.id}`, tl.on ? 'ready' : 'off', tl.on ? 'off' : 'ready', 'yard running', 'the tool reports the new state']], ok: `Turn ${tl.name} ${tl.on ? 'off' : 'on'}`, end: () => { S.tools = Object.assign({}, S.tools, { [key]: Object.assign({}, S.tools[key], { [tl.id]: !tl.on }) }); }, done: `${tl.name} is ${tl.on ? 'off' : 'ready'} in yard ${yn}` },
      addproject: { title: `Add project ${ap.name} to yard ${yn}?`, from: f.h.label, tags: ['mutation', 'reversible', 'yard-runtime'], undo: 'yes, remove the project from the yard', mark: ap.mode === 'folder' ? 'folder copy: not verified' : '', cons: ap.mode === 'git' ? [`Copies the repository ${ap.url} into yard ${yn}.`, 'Nothing changes on the Git server.'] : ap.mode === 'folder' ? [`Copies the folder ${ap.url} from this computer into yard ${yn}.`, 'The folder on this computer stays as it is.'] : [`Yard ${yn} works on the folder ${ap.url} itself. Nothing is copied.`, 'A change made in the yard is a change to that folder.'], steps: [[ap.mode === 'git' ? 'project.clone' : ap.mode === 'folder' ? 'project.sync' : 'project.bind', `${yid}/${ap.name}`, 'absent', 'registered', 'the name is free in this yard', 'the yard lists the project']], ok: 'Add project', work: `${ap.mode === 'folder' ? 'Copying' : 'Adding'} ${ap.name} ${ap.mode === 'folder' ? 'into' : 'to'} ${yn}…`, end: () => { S.added = Object.assign({}, S.added, { [key]: (S.added[key] || []).concat([{ name: ap.name, mode: ap.mode === 'git' ? 'clone' : ap.mode === 'folder' ? 'sync' : 'bind', target: '' }]) }); }, done: `${ap.name} is in yard ${yn}` },
      cleanup: { title: `Clean up yard ${yn}?`, from: f.h.label, tags: ['mutation', 'irreversible', 'yard-runtime'], cons: ['Removes caches and temporary files that can be made again.', 'Projects and their files stay in place.'], steps: [['cleanup', yid, '14 GB of caches', 'removed', 'yard running', 'the space is free']], ok: 'Clean up', work: `Cleaning up ${yn}…`, done: `Yard ${yn} is cleaned up` },
      teardown: { title: `Remove yard ${yn} from ${f.h.label}?`, from: f.h.label, tags: ['destruction', 'irreversible', 'yard-runtime'], cons: ['Deletes the yard with everything that was copied into it.', 'Folders of the host that the yard used in place stay.'], steps: [['teardown', yid, 'present', 'absent', 'no other operation is running', 'the host no longer lists the yard']], ok: 'Remove yard', danger: true, defNo: true, done: `Plan confirmed. In the product yard ${yn} would now be removed.` },
      update: { title: `Update Subyard on ${S.page === 'yard' ? f.h.label : ph.label}?`, from: S.page === 'yard' ? f.h.label : ph.label, tags: ['mutation', 'irreversible', 'host-runtime'], ch: 'the host', root: 'maybe', rootFor: 'update Subyard', rootSteps: ['replace the system parts of Subyard'], cons: ['Installs the newest Subyard on this host.', 'Brings its saved settings up to date.'], steps: [['update', (S.page === 'yard' ? f.h : ph).hostId, 'Subyard 0.43.1', 'newest release', 'no other operation is running', 'the new version answers']], ok: 'Update Subyard', work: 'Updating Subyard…', done: 'Subyard is up to date' },
      migrate: { title: `Finish the update on ${f.h.label}?`, from: f.h.label, tags: ['mutation', 'irreversible', 'host-runtime'], ch: 'the host', cons: ['Brings the saved settings of this host to the form the installed Subyard expects.'], steps: [['migrate', f.h.hostId, 'migration waiting', 'current', 'no other operation is running', 'the host accepts changes']], ok: 'Finish update', work: `Finishing the update on ${f.h.label}…`, end: () => { S.op = null; }, done: `${f.h.label} accepts changes again. Review a new plan to stop the yard.` },
      firstyard: { title: `Create your first yard on ${where}?`, from: srv ? SRV : 'This computer', host: srv ? { id: 'cedar', label: SRV } : { id: 'local', label: 'This computer' }, tags: ['mutation', 'recreatable', 'host-incus', 'yard-runtime'], undo: 'yes, remove the yard', ch: `${where} and the new yard`, root: 'yes', rootFor: 'create your first yard', rootSteps: ['install the yard system (Incus) and one small helper program', 'let your account manage yards', 'set up the network that yards use'], fpTitle: 'Key of this computer', mark: srv && herdr ? '+key grant: 0.43.0' : '', fp: srv && herdr ? [['Public part, made on this computer', FP_HERE]] : null, fpNote: 'Only this public part is sent. The private part stays on this computer.', cons: [`Sets up the yard system (Incus) on ${where}.`, 'Creates the yard “default”.'].concat(herdr ? ['Turns on Herdr in the yard.'] : [], frTools.length ? [`Turns on ${frTools.join(', ')}.`] : [], srv && herdr ? ['Lets this computer open the yard: adds its public key to the yard.'] : []), steps: [['init', (srv ? 'cedar' : 'juniper') + '/default', 'absent', 'initialized, running', 'the host check passed', 'the yard answers']].concat(herdr ? [['herdr.up', (srv ? 'cedar' : 'juniper') + '/default', 'absent', 'installed, running', 'init step succeeded', 'the service answers']] : []), ok: 'Create yard', setup: true },
      /* secrets: the value follows after the confirmation, over a protected stream */
      secretadd: { title: `Store ${sec.name} on ${ph.label}?`, from: ph.label, tags: ['mutation', 'reversible', 'security'], ch: 'the host', mark: '+secret intake: 0.43.0', cons: [`Stores ${sec.name} on ${ph.label}, encrypted.`, 'Yards that will see it: web.', 'The hosts it shares secrets with receive it encrypted: juniper, harbor.'], steps: [['keys.add', `${ph.hostId}/${sec.name}`, 'absent', 'stored', 'the name is free', 'the ledger lists the record']], ok: 'Continue', secret: true, done: `${sec.name} is stored on ${ph.label}` },
      secretrot: { title: `Replace ${sec.name} on ${ph.label}?`, from: ph.label, tags: ['mutation', 'irreversible', 'security'], ch: 'the host', mark: '+secret intake: 0.43.0', cons: ['The new value takes the place of the old one on this host and on the hosts it shares secrets with.', 'The old value is not kept.'], steps: [['keys.rotate', `${ph.hostId}/${sec.name}`, 'current value', 'new value', 'the record exists', 'the ledger lists the new revision']], ok: 'Continue', secret: true, done: `${sec.name} has a new value on ${ph.label}` },
      gh: { title: `Connect GitHub on ${ph.label}?`, from: ph.label, tags: ['mutation', 'reversible', 'security'], ch: 'the host', mark: '+secret intake: 0.43.0', cons: [`Stores the key of the GitHub App on ${ph.label}, encrypted.`, 'Yards with the GitHub environment can then reach the repositories the App was given.', 'Nothing changes on GitHub.'], steps: [['profile.setup', `${ph.hostId}/github`, 'not connected', 'connected', 'App ID and installation ID are numbers', 'GitHub answers for this App']], ok: 'Continue', secret: true, end: () => { S.ghOn = Object.assign({}, S.ghOn, { [ph.id]: true }); }, done: `GitHub is connected on ${ph.label}` },
    };
    if (S.plan === 'shstep') D.shstep = shPlan();
    if (S.plan === 'shjoin') D.shjoin = shJoinPlan();
    const d = D[S.plan] || D.stop;
    if (!d.host) d.host = hosts().find(h => h.label === d.from) || ph;
    return d;
  }
  /* Three plain facts on top of every plan; the host's own classes move to Details. */
  function planFacts(d) {
    const t = d.tags; const rec = t[1];
    const undo = d.undo || (rec === 'reversible' ? 'yes' : rec === 'recreatable' ? 'yes, by setting it up again' : 'no');
    const ch = d.ch || (t.includes('external-system') ? 'another service' : t.includes('yard-runtime') ? 'this yard' : t.some(x => /^host-|^trust$/.test(x)) ? 'the host' : 'saved settings');
    const local = d.host.id === 'local';
    const root = !d.root ? 'not needed' : !local && !S.srvpw ? 'not asked: this server gives administrator rights without one' : d.root === 'maybe' ? 'may be asked' : 'needed';
    return `<dl class="pfacts"><div><dt>Can be undone</dt><dd>${undo}</dd></div><div><dt>Changes</dt><dd>${ch}</dd></div><div class="needs soon"><dt>Administrator password</dt><dd>${root} ${soon('root steps: 0.43.0')}</dd></div></dl>`;
  }
  /* A server is asked only when its plan says that this account needs a password there. */
  const needsPassword = d => !!d.root && (d.host.id === 'local' || S.srvpw);
  function stepHTML(s, skip) {
    return `<div class="step"><div class="line"><b class="mono">${s[0]}</b><span class="tag${skip ? '' : ' acc'}">${skip ? 'skip' : 'apply'}</span><span class="mono dim">${s[1]}</span></div><div class="arrow"><span class="mono">${esc(s[2])}</span>${ic('arrow')}<b class="mono">${esc(s[3])}</b></div><small class="cap">Before: ${s[4]}. Verify: ${s[5]}.</small></div>`;
  }
  /* mark: the whole dialog needs data or a plan that is marked. */
  const dlg = (title, sub, body, foot, label, mark) => `<div class="ovl" data-ovl><div class="dialog" role="dialog" aria-modal="true" aria-label="${esc(label || title.replace(/<[^>]+>/g, ''))}"><div class="dhead"><h1>${title}</h1>${sub || mark ? `<p>${sub || ''}${mark ? ' ' + mk(mark) : ''}</p>` : ''}</div><div class="dbody${mc(mark)}">${body}</div><div class="dfoot">${foot}</div></div></div>`;
  const pwField = (id, label) => `<div class="blist"><div class="erow"><label for="${id}">${label}</label><span class="pwf"><input id="${id}" data-k="${id}" data-af type="password" autocomplete="off" spellcheck="false">${btn(ic('eye') + '<span>Show</span>', `data-act="pwshow" data-arg="${id}" aria-pressed="false" data-k="${id}-show"`, 'sm flat')}</span></div></div>`;
  const cancelBtn = () => btn('Cancel', 'data-act="closeovl" data-k="d-close"');
  function overlay() {
    const o = S.overlay; if (!o) return '';
    if (o === 'palette') return palette();
    if (SHOVL.includes(o)) return shOverlay();
    const ph = findHost(S.h); const f = findYard(S.y);
    if (o === 'plan') {
      const d = planDef();
      const tagc = t => t === 'irreversible' || t === 'destruction' ? ' err' : t === 'security' || t === 'trust' ? ' warn' : '';
      const details = `<div class="chips" aria-label="Classes given by the host">${d.tags.map((t, i) => `<span class="tag${tagc(t)}">${i === 0 ? 'effect: ' : i === 1 ? 'recovery: ' : ''}${t}</span>`).join('')}</div>
        <div><h3>Steps (${d.steps.length})</h3><div class="blist">${d.steps.map(s => stepHTML(s, d.skip)).join('')}</div></div>
        <p class="cap">${d.multi ? `${d.multi} plans from ${d.from}, one per yard. Each is confirmed with its own digest and works once.` : 'Plan digest <span class="mono">sha256:5d0c…e91a</span>'}</p>`;
      return dlg(d.title, `Checked by ${d.from} · valid for <b id="exp" aria-live="off">4:41</b>`,
        `${planFacts(d)}
        ${d.fp ? `<div><h3>${d.fpTitle || 'Server key'} ${d.fpMark ? mk(d.fpMark) : ''}</h3><div class="blist${mc(d.fpMark)}">${d.fp.map(x => `<div class="brow compact"><span class="rt"><small>${x[0]}</small><span class="fp">${x[1]}</span></span><span class="rs">${copy('Fingerprint')}</span></div>`).join('')}</div><p class="cap" style="margin-top:6px">${d.fpNote}</p></div>` : ''}
        <div><h3>What will happen</h3><div class="blist"><ul class="cons">${d.cons.map(c => `<li>${c}</li>`).join('')}</ul></div></div>
        ${disc('plan', 'Details', details, V.adv)}
        <p class="cap">This confirmation works once. ${d.defNo ? 'Read it before you confirm: the host asks you to decide deliberately.' : ''}</p>`,
        `<span id="planfoot" style="display:contents">${btn('Discard', `data-act="discard" data-k="pl-discard"${d.defNo ? ' data-af' : ''}`)}${btn(d.ok, `data-act="execute" data-k="pl-ok"${d.defNo ? '' : ' data-af'}`, d.danger ? 'destructive' : 'suggested')}</span>`, null, d.mark);
    }
    if (o === 'sudo') {
      const d = planDef();
      return dlg('Administrator password needed', '',
        `<p>To ${d.rootFor || 'do this'} on ${placeOf(d.host)}, Subyard needs administrator rights. With them it does this:</p>
        <div class="blist"><ul class="cons">${(d.rootSteps || ['apply the yard’s settings with administrator rights']).map(x => `<li>${x}</li>`).join('')}</ul></div>
        ${pwField('pw', 'Administrator password of ' + placeOf(d.host))}
        ${S.pwErr ? `<p class="errline" role="alert">${st('error', { bare: true })}${S.pwErr === 'bad' ? (d.host.id === 'local' ? 'That password was not accepted.' : 'The server did not accept it. The password is wrong, or the server asks for more than a password, which Veranda cannot answer.') : 'Type the password to continue.'}</p>` : ''}
        <p class="cap">${d.host.id === 'local' ? 'Veranda hands the password to the system and does not keep it.' : `The password goes to ${d.host.label} over the connection Veranda has checked, for this one operation. Neither side keeps it.`}</p>`,
        `${btn('Cancel', 'data-act="pwcancel" data-k="pw-cancel"')}${btn('Continue', 'data-act="pwok" data-k="pw-ok"', 'suggested')}`, null, '+root prompt: 0.43.0');
    }
    if (o === 'oprun') { const d = S.opPlan ? (() => { const keep = S.plan; S.plan = S.opPlan; const x = planDef(); S.plan = keep; return x; })() : null;
      const steps = d ? d.steps : [['power', 'atlas/web', 'running', 'stopped', 'captured instance configuration and owner context', 'instance stopped before desired power commit']];
      return dlg(S.opTitle ? S.opTitle.replace(/…$/, '') : 'Stopping web', 'Started 0:08 ago', `<div><h3>Steps (${steps.length}) ${needs('per-step events: RPC')}</h3><div class="blist needs">${steps.map(s => stepHTML(s)).join('')}</div></div><p class="cap">The host reports only that the operation started and when it finishes. Marking each step as it completes needs new events.</p>`, btn('Close', 'data-act="closeovl" data-af data-k="d-close"')); }
    if (o === 'opfail') return dlg('Stop yard web failed', 'atlas.example refused the operation. Nothing was retried.',
      `<div class="blist"><div class="brow" style="align-items:flex-start">${st('error', { bare: true })}<span class="rt"><b class="wrap2">The host must finish an update before it accepts changes</b>${V.adv ? '<small>release activation is blocked · <span class="mono">precondition-blocked</span></small>' : ''}</span></div></div>
      <div><h3>What the host reported (2)</h3><div class="blist">
        <div class="brow wrapn"><span class="rt"><b class="wrap2">Yard default has a settings change that waits for its start</b><small>Start the yard, then try again.</small></span><span class="rs">${btn('Start yard default', 'data-act="start" data-arg="atlas/default" data-k="of-start"', 'sm')}</span></div>
        <div class="brow wrapn"><span class="rt"><b class="wrap2">An update of Subyard on this host is not finished</b><small>Finishing it takes a moment.</small></span><span class="rs">${btn('Finish update…', 'data-act="plan" data-arg="migrate" data-k="of-migrate"', 'sm suggested')}</span></div></div></div>
      <p class="cap">When both are done, review a new plan. A report for support holds everything Veranda saw.</p>`,
      `${btn('Save report', 'data-act="report" data-k="d-report"')}${btn('Close', 'data-act="closeovl" data-af data-k="d-close"', 'suggested')}`);
    if (o === 'opunknown') return dlg('Outcome unknown', 'Stop yard web · atlas.example',
      `<div class="blist"><div class="brow" style="align-items:flex-start">${st('unknown', { bare: true })}<span class="rt"><b class="wrap2">The connection dropped after the host accepted the plan</b><small>The yard may or may not have stopped. Veranda will not send the operation again: a confirmation works once.</small></span></div></div>
      <div><h3>What to do</h3><div class="blist"><ul class="cons"><li>Refresh to read the current state from the host.</li><li>If the yard is still running, review a new plan.</li></ul></div></div>
      <p class="cap">Until you refresh, the yard shows Unknown in the navigator and on its page. This survives a restart of Veranda.</p>`,
      `${btn('Close', 'data-act="closeovl" data-k="d-close"')}${btn('Refresh state', 'data-act="unkrefresh" data-af data-k="d-refresh"', 'suggested')}`);
    if (o === 'setting') return settingDialog();
    if (o === 'addproject') {
      const local = f.h.id === 'local'; const m = S.ap === 'bind' && !local ? 'git' : S.ap;
      const seg = [['git', 'From a Git address'], ['folder', 'From a folder on this computer']].concat(local ? [['bind', 'Use a folder in place']] : []);
      const name = `<div class="erow"><label for="ap-name">Name in the yard (optional)</label><input id="ap-name" data-k="ap-name" type="text" placeholder="tide-charts" spellcheck="false" autocomplete="off"></div>`;
      const folder = `<div class="brow"><span class="rt"><small>Folder</small><b class="mono wrap2">~/Projects/tide-charts</b></span><span class="rs">${btn('Choose folder…', 'data-act="toast" data-arg="The folder chooser of your desktop opens here." data-k="ap-pick"', 'sm')}</span></div>`;
      const body = m === 'git' ? `<div class="blist"><div class="erow"><label for="ap-url">Git address</label><input id="ap-url" data-k="ap-url" data-af type="text" value="git@git.example:tidewatch/tide-charts.git" spellcheck="false" autocomplete="off"></div>${name}</div>
          <p class="cap" id="ap-priv">Private repository on GitHub? <button type="button" class="lnk" data-act="togh" data-k="ap-gh">Connect GitHub first</button>.</p>`
        : m === 'folder' ? `<div class="needs"><div class="blist">${folder}${name}</div></div><p class="cap">The folder is copied into the yard. The one on this computer stays as it is. ${needs('folder copy: not verified')}</p>`
        : `<div class="blist">${folder}${name}</div><p class="cap">The yard works on the folder itself. Nothing is copied.</p>`;
      return dlg('Add project', `To yard ${f.y.name} on ${f.h.label}`,
        `<div class="seg3" role="group" aria-label="Where the project comes from">${seg.map(s => `<button type="button" class="btn sm" data-act="apmode" data-arg="${s[0]}" aria-pressed="${m === s[0]}" data-k="apm-${s[0]}">${s[1]}</button>`).join('')}</div>${body}`,
        `${cancelBtn()}${btn('Review plan', 'data-act="apreview" data-k="ap-review"', 'suggested')}`);
    }
    if (o === 'install') {
      const i = S.inst || { mode: 'install', phase: 'ask' }; const where = 'quarry.example'; const up = i.mode === 'update';
      const title = `${up ? 'Update' : 'Install'} Subyard on ${where}`;
      if (i.phase === 'ask') return dlg(title, up ? 'Subyard 0.42.1 is there now' : 'Subyard is the program that runs your yards', installList(where, up), `${cancelBtn()}${btn(up ? 'Update' : 'Install', 'data-act="instrun" data-k="in-run" data-af', 'suggested')}`);
      if (i.phase === 'run') return dlg(title, 'In progress', installLines('run', where), btn('Working…', 'disabled data-k="in-wait"'));
      return dlg(title, 'Done', `${installLines('done', where)}<div class="blist"><div class="brow">${st('ok', { bare: true, label: 'Done' })}<span class="rt"><b class="wrap2">Subyard 0.43.1 is ${up ? 'now ' : ''}installed on ${where}</b><small>Veranda can connect to it.</small></span></div></div>`, btn('Continue', 'data-act="instdone" data-k="in-done" data-af', 'suggested'));
    }
    if (o === 'secret') {
      const s = S.sec || { name: 'npm-token', kind: 'value' }; const file = s.kind === 'file';
      const entry = file
        ? `<div class="blist"><div class="brow"><span class="rt"><small>${S.plan === 'gh' ? 'Key file of the App' : 'File'}</small><b class="mono wrap2">${S.gh.file || 'No file chosen'}</b></span><span class="rs">${btn('Choose file…', 'data-act="ghfile" data-k="sec-file" data-af', 'sm')}</span></div>
            <div class="brow"><span class="rt"><b class="wrap2">Delete the downloaded file afterwards</b><small>A key file should not stay in the Downloads folder.</small></span><span class="rs">${sw(true, 'Delete the downloaded file afterwards', 'data-act="swtoggle" data-k="sec-del"')}</span></div></div>`
        : pwField('sec-v', 'Value');
      return dlg(S.plan === 'gh' ? 'Send the key of the GitHub App' : S.plan === 'secretrot' ? `New value of ${s.name}` : `Enter ${s.name}`, `For ${ph.label}`,
        `${entry}${S.secErr ? `<p class="errline" role="alert">${st('error', { bare: true })}${file ? 'Choose the file to continue.' : 'Type the value to continue.'}</p>` : ''}
        <div class="blist"><dl class="facts"><dt>Stored on</dt><dd>${ph.label}, encrypted</dd><dt>Yards that will see it</dt><dd>${S.plan === 'gh' ? 'yards with the GitHub environment' : 'web'}</dd></dl></div>
        <p class="cap">It goes straight to ${ph.label} over the connection Veranda has checked. Veranda does not keep it and cannot show it again.</p>`,
        `${cancelBtn()}${btn('Save', 'data-act="secsave" data-k="sec-save"', 'suggested')}`, null, '+secret intake: 0.43.0');
    }
    if (o === 'secretadd') return dlg('Add a secret', 'On ' + ph.label,
      `<div class="blist"><div class="erow"><label for="sa-name">Name</label><input id="sa-name" data-k="sa-name" data-af type="text" value="npm-token" spellcheck="false" autocomplete="off"></div><div class="erow"><label for="sa-kind">Kind</label><select id="sa-kind" data-k="sa-kind"><option value="value">Text, such as a password or token</option><option value="file">File, such as a key file</option></select></div><div class="erow"><label for="sa-for">Yards that may use it</label><select id="sa-for" data-k="sa-for"><option>Only yard web</option><option>All yards of ${ph.label}</option></select></div></div>
      <p class="cap">You enter the value after you have confirmed the plan.</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="saview" data-k="sa-review"', 'suggested')}`, null, '+secret intake: 0.43.0');
    if (o === 'github') return dlg('Connect GitHub', 'On ' + ph.label,
      `<div class="blist"><div class="erow"><label for="gh-app">App ID</label><input id="gh-app" data-k="gh-app" data-af type="text" inputmode="numeric" value="482913" autocomplete="off"></div><div class="erow"><label for="gh-inst">Installation ID</label><input id="gh-inst" data-k="gh-inst" type="text" inputmode="numeric" value="61077245" autocomplete="off"></div>
        <div class="brow"><span class="rt"><small>Key file of the App (.pem)</small><b class="mono wrap2">${S.gh.file || 'No file chosen'}</b></span><span class="rs">${btn('Choose file…', 'data-act="ghfile" data-k="gh-file"', 'sm')}</span></div></div>
      <p class="cap">Both numbers are on the page of your GitHub App. <button type="button" class="lnk" data-act="toast" data-arg="The guide “Create the GitHub App” opens in your browser." data-k="gh-how">How to create the GitHub App</button></p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="ghreview" data-k="gh-review"', 'suggested')}`, null, '+secret intake: 0.43.0');
    if (o === 'orcapair') {
      if (S.orca === 'link') return dlg('The pairing link is ready', `Yard ${f.y.name} on ${f.h.label}`,
        `<div class="blist"><div class="brow wrapn">${ic('link')}<span class="rt"><b class="wrap2">Paste the link into Orca on this computer</b><small>Orca asks for a pairing link when you add a server. The link works once and is not shown here.</small></span><span class="rs">${btn(ic('copy') + ' Copy pairing link', 'data-act="toast" data-arg="Pairing link copied" data-k="or-copy" data-af', 'sm suggested')}</span></div></div>
        <p class="cap">Veranda clears the link from the clipboard after one minute.</p>`,
        `${cancelBtn()}${btn('Done', 'data-act="orcadone" data-k="or-done"', 'suggested')}`, null, '+pairing: 0.43.0');
      return dlg('Connect Orca on this computer', `Yard ${f.y.name} on ${f.h.label}`,
        `<div><h3>What will happen</h3><div class="blist"><ul class="cons"><li>${f.h.label} makes a one-time pairing link for this computer.</li><li>Orca on this computer reaches the yard through Tailscale.</li><li>Orca in the yard restarts. Another computer that uses it is interrupted for a moment.</li><li>The link is never shown on screen.</li></ul></div></div>`,
        `${btn('Cancel', 'data-act="closeovl" data-k="d-close" data-af')}${btn('Get pairing link', 'data-act="orcalink" data-k="or-link"', 'suggested')}`, null, '+pairing: 0.43.0');
    }
    if (o === 'oldentry') return dlg('Replace the old entry in Herdr?', 'Herdr on this computer',
      `<div class="blist"><div class="brow">${st('attn', { bare: true, label: 'Old' })}<span class="rt"><b class="wrap2">“${machineName(f)}”, added 3 Dec</b><small>It points to an earlier copy of yard ${f.y.name}. The yard was created anew since then.</small></span></div></div>
      <div><h3>What will happen</h3><div class="blist"><ul class="cons"><li>Removes that entry from Herdr on this computer.</li><li>Adds yard ${f.y.name} again under the same name.</li><li>Nothing changes in the yard.</li></ul></div></div>`,
      `${btn('Cancel', 'data-act="closeovl" data-k="d-close" data-af')}${btn('Replace entry', 'data-act="oldreplace" data-k="oe-ok"', 'suggested')}`, null, '+app link: 0.43.0');
    if (o === 'phone') return dlg('Connect a phone or another computer', `${appById(S.appId).name} in yard ${f.y.name}`,
      cannot(`Veranda cannot set up ${appById(S.appId).name} for another device yet.`, { mark: 'pairing of a phone: RPC', more: 'A phone reaches the yard through Tailscale and needs a pairing made on the host.', cmd: S.appId === 'orca' ? 'yard orca pair --mobile' : 'yard herdr pair --key …' }),
      btn('Close', 'data-act="closeovl" data-af data-k="d-close"', 'suggested'));
    if (o === 'repoconnect') return dlg('Connect a settings repository', 'On this computer',
      `<div class="blist"><div class="erow"><label for="rc-url">Git address of the repository</label><input id="rc-url" data-k="rc-url" data-af type="text" value="git@git.example:config/subyard-config.git" spellcheck="false" autocomplete="off"></div><div class="erow"><label for="rc-host">Name of this computer in the repository ${needs('verify flag')}</label><input id="rc-host" data-k="rc-host" type="text" value="juniper" spellcheck="false" autocomplete="off"></div></div>
      <div class="blist"><div class="brow"><span class="rt"><b class="wrap2">The repository is empty</b><small>Start it with the settings of this computer. ${needs('verify flag')}</small></span><span class="rs"><button type="button" class="sw-t" role="switch" aria-checked="false" aria-label="The repository is empty" data-act="swtoggle" data-k="rc-init"></button></span></div></div>
      <p class="cap">Git signs in with this computer’s own keys. An address with a user name, password or token in it is refused.</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="plan" data-arg="repoconnect" data-k="rc-review"', 'suggested')}`);
    if (o === 'createyard') return dlg('Create yard', 'On ' + ph.label,
      `<div class="blist"><div class="erow"><label for="cy-name">Yard name</label><input id="cy-name" data-k="cy-name" data-af type="text" value="sandbox" spellcheck="false" autocomplete="off"></div><div class="erow"><label for="cy-preset">Start from</label><select id="cy-preset" data-k="cy-preset"><option>default</option><option>android</option></select></div></div>
      <div><h3>Turn on in the new yard</h3><div class="blist"><div class="brow compact"><span class="rt"><b>Herdr</b></span><span class="rs">${sw(true, 'Turn on Herdr in the new yard', 'data-act="swtoggle" data-k="cy-herdr"')}</span></div><div class="brow compact"><span class="rt"><b>Lathe and Plumb</b></span><span class="rs">${sw(true, 'Turn on Lathe and Plumb in the new yard', 'data-act="swtoggle" data-k="cy-tools"')}</span></div></div></div>
      <p class="cap">A new yard has no app and no coding tool turned on unless you choose them here.</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="plan" data-arg="createyard" data-k="cy-review"', 'suggested')}`);
    if (o === 'trustadd') { const cand = regList(ph).filter(r => !r[4]); return dlg('Trust a host', 'From ' + ph.label,
      `<div class="blist"><div class="erow"><label for="ta-peer">Server ${soon('host list: 0.43.0')}</label><select id="ta-peer" data-k="ta-peer" data-af>${cand.map(r => `<option>${r[0]} · ${r[1]}</option>`).join('') || '<option>juniper · dev@juniper.example</option>'}</select></div><div class="brow"><span class="rt"><b class="wrap2">Sync only when asked</b><small>Do not exchange secrets with this host by itself.</small></span><span class="rs"><button type="button" class="sw-t" role="switch" aria-checked="false" aria-label="Sync only when asked" data-act="swtoggle" data-k="ta-manual"></button></span></div></div>
      <p class="cap">The choice is the servers ${ph.label} knows and does not share secrets with yet. Add another one under “Servers this host knows” first.</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="plan" data-arg="trustadd" data-k="ta-review"', 'suggested')}`); }
    if (o === 'regadd') return dlg('Add a server', 'Known to ' + ph.label,
      `<div class="blist"><div class="erow"><label for="ra-dest">Address, as ${ph.label} reaches it</label><input id="ra-dest" data-k="ra-dest" data-af type="text" value="dev@lab-03.example" spellcheck="false" autocomplete="off"></div></div>
      <p class="cap">${ph.label} connects by itself. The plan shows the key fingerprint and the yards it found, and nothing is saved before you confirm.</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="plan" data-arg="regadd" data-k="ra-review"', 'suggested')}`);
    if (o === 'regrename') return dlg('Rename this host', 'The name other servers know ' + ph.label + ' by',
      `<div class="blist"><div class="erow"><label for="rr-id">New name</label><input id="rr-id" data-k="rr-id" data-af type="text" value="${ph.hostId}-eu" spellcheck="false" autocomplete="off"></div></div>
      <p class="cap">This name stands for the host in the shared settings and in the lists of other servers. The name shown in Veranda’s navigator is separate.</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="plan" data-arg="regrename" data-k="rr-review"', 'suggested')}`);
    if (o === 'resolve') return dlg('Resolve conflict: github-app-key', ph.label + ' · changed on two hosts at once',
      `<p class="cap">Choose the version to keep. Values are never shown.</p><div class="blist"><label class="brow radio"><input type="radio" name="rev" checked data-k="rv-1" data-af><span class="rt"><b>Saved on atlas</b><small>today 08:12${V.adv ? ' · <span class="mono">r-7c2e</span>' : ''}</small></span></label><label class="brow radio"><input type="radio" name="rev" data-k="rv-2"><span class="rt"><b>Saved on juniper</b><small>today 08:09${V.adv ? ' · <span class="mono">r-a91f</span>' : ''}</small></span></label></div>
      <p class="cap">Neither is right? ${nb(`<button type="button" class="lnk" data-act="plan" data-arg="secretrot" data-sec="github-app-key" data-k="rv-new">Enter a new value instead</button>`)} ${soon('secret intake: 0.43.0')}</p>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="toastclose" data-arg="Plan requested: keep the version saved on atlas" data-k="rv-review"', 'suggested')}`);
    if (o === 'linkyards') return dlg('Link yards', 'On ' + ph.label,
      `<div class="blist"><div class="erow"><label for="ln-a">From</label><select id="ln-a" data-k="ln-a" data-af><option>docs</option><option>default</option><option>android</option></select></div><div class="erow"><label for="ln-b">To</label><select id="ln-b" data-k="ln-b"><option>web</option><option>default</option></select></div><div class="erow"><label for="ln-p">Port (leave empty to link both directions on all ports)</label><input id="ln-p" data-k="ln-p" type="text" value="5432" spellcheck="false" autocomplete="off"></div></div>`,
      `${cancelBtn()}${btn('Review plan', 'data-act="plan" data-arg="link" data-k="ln-review"', 'suggested')}`);
    if (o === 'shortcuts') {
      const k = (keys, t) => `<div class="brow compact"><span class="rt"><b>${t}</b></span><span class="rs">${keys.map(x => `<span class="kbd">${x}</span>`).join(' ')}</span></div>`;
      return dlg('Keyboard shortcuts', '', `<div class="blist">${k(['Ctrl', 'K'], 'Search hosts, yards and settings')}${k(['Alt', '1…5'], 'Switch section of the selected host or yard')}${k(['F5'], 'Refresh')}${k(['Esc'], 'Close a dialog or go back')}${k(['F10'], 'Main menu')}</div>`, btn('Close', 'data-act="closeovl" data-af data-k="d-close"'));
    }
    return '';
  }
  function settingDialog() {
    const sc = scope();
    const s = curSettings().find(x => x.n === S.set) || curSettings()[0];
    const owner = x => x === 'yard' ? 'Yard ' + (sc.y ? sc.y.name : '') : x === 'host' ? sc.h.label : 'All hosts';
    const storeW = st2 => st2 === 'Git' ? 'shared settings' : st2 === 'local' ? 'saved on this host' : '';
    const lay = s.layers ? s.layers.map(l => [l[0].replace('Host atlas', sc.h.label).replace('Shipped default', 'Built-in default'), l[1], l[2], l[3]]) : (s.src === 'default' ? [['Built-in default', '', s.v, 'effective']] : [[owner(s.src), s.store, s.v, s.bad ? 'not valid' : 'effective'], ['Built-in default', '', s.d || 'not set', 'overridden']]);
    const file = s.kind === 'file';
    const scopes = s.scopes.filter(x => sc.yard || x !== 'yard');
    let editor;
    if (file) editor = cannot('Veranda cannot show or change the contents of a file setting yet.', { mark: 'file settings: RPC', more: `This one is set for ${sc.h.label}. Its contents are used as they are.`, cmd: `yard${sc.cli ? ' -Y ' + sc.cli : ''} config edit ${s.n} --scope host` });
    else {
      const input = s.type === 'boolean' ? `<select id="sv" data-k="sv" data-af><option${s.v === 'true' ? ' selected' : ''} value="true">yes</option><option${s.v === 'false' ? ' selected' : ''} value="false">no</option></select>` : s.en ? `<select id="sv" data-k="sv" data-af>${s.en.map(e => `<option${e === s.v ? ' selected' : ''}>${e}</option>`).join('')}</select>` : `<input id="sv" data-k="sv" data-af type="text" inputmode="${s.type === 'port' || s.type === 'integer' ? 'numeric' : 'text'}" value="${esc(s.n === 'SSH_PORT' ? '2240' : s.bad ? '12GiB' : s.v)}" spellcheck="false" autocomplete="off">`;
      editor = `<div><h3>New value</h3><div class="blist"><div class="erow"><label for="sv">${s.desc}${s.range ? ' · ' + s.range : ''}${V.adv ? ' · ' + s.type : ''}</label>${input}</div><div class="erow"><label for="ss">Save for</label><select id="ss" data-k="ss">${scopes.map(x => `<option>${owner(x)}</option>`).join('')}</select></div>
        <div class="erow"><label for="sg">Keep it</label><select id="sg" data-k="sg"><option>On this host only</option>${s.syncable ? '<option>In the shared settings (Git repository)</option>' : ''}</select></div></div></div>`;
    }
    return dlg(s.desc, `<span class="mono">${s.n}</span>${V.adv ? ' · ' + s.owner : ''} · ${s.bad ? 'saved' : 'now'} for ${sc.name}: <b class="mono">${esc(s.v)}</b>`,
      `<p class="cap needs soon" style="padding:4px 8px">The title above is the host’s own one-line description of the setting. ${soon('descriptions: 0.43.0')}</p>
      ${s.bad ? `<div class="blist needs soon"><div class="brow">${st('error', { bare: true, label: 'Not valid' })}<span class="rt"><b class="wrap2">The saved value does not load</b><small>${s.bad}</small></span><span class="rs">${soon('settings check: 0.43.0')}</span></div></div>` : ''}
      <div><h3>Where the value comes from (top wins)</h3><div class="blist">${lay.map((l, i) => `<div class="layer${l[3] === 'overridden' ? ' over' : ''}">${l[3] === 'effective' ? st('ok', { bare: true, label: 'In use' }) : l[3] === 'not valid' ? st('error', { bare: true, label: 'Not valid' }) : st('stopped', { bare: true, label: 'Hidden by the one above' })}<span class="rt"><b>${l[0]}${l[1] ? ' · ' + storeW(l[1]) : ''}</b>${i === 0 && s.layers ? `<small>Reset falls back to 2230 from ${sc.h.label}</small>` : ''}</span><span class="cap">${l[3] === 'effective' ? 'in use' : l[3] === 'overridden' ? 'hidden' : l[3]}</span><span class="val">${esc(l[2])}</span>${i === 0 && l[3] !== 'overridden' && s.src !== 'default' && !file ? btn('Reset', 'data-act="plan" data-arg="unset" data-k="sd-reset"', 'sm') : ''}</div>`).join('')}</div></div>
      ${editor}
      ${file ? '' : `<p class="cap">Takes effect <b>${WHEN[s.applies] || s.applies}</b>.${s.bad ? ' The yard loads again once the value is valid.' : ''}</p>`}
      ${SHD.rows.includes(s.n) && !file && hosts().filter(h => h.status !== 'none').length > 1 ? `<div class="blist"><button type="button" class="brow compact" data-act="shset" data-arg="${s.n}" data-k="sd-all">${ic('layers')}<span class="rt"><b>See this setting on all hosts</b><small>It can be shared: one value for every connected host</small></span>${ic('next', 'dim')}</button></div>` : ''}`,
      file ? btn('Close', 'data-act="closeovl" data-af data-k="d-close"', 'suggested') : `${cancelBtn()}${btn('Review change', 'data-act="plan" data-arg="set" data-k="sd-review"', 'suggested')}`, 'Setting ' + s.desc);
  }

  /* ---------- search: hosts, yards, their sections and settings; it opens pages and launches nothing ---------- */
  const SETTINGS_OF = 'Settings of web on atlas.example';
  function paletteItems() {
    const items = [];
    for (const h of hosts()) {
      items.push({ k: 'Hosts', icn: hicon(h), t: h.label, d: STM[h.status === 'ok' ? 'ok' : h.status][1], key: h.id, type: 'host' });
      for (const y of h.yards) items.push({ k: 'Yards', icn: 'yard', t: y.name, d: `${h.status === 'offline' ? 'Last seen' : STM[ystate(h, y)][1]} · ${h.label}`, key: `${h.id}/${y.name}`, type: 'yard' });
      if (h.status === 'ok') HOST_TABS.slice(1).forEach(t => items.push({ k: 'Sections', icn: t[2], t: t[1], d: h.label, key: h.id + '|' + t[0], type: 'tab' }));
    }
    VD.settings.forEach(s => items.push({ k: SETTINGS_OF, icn: 'sliders', t: s.desc, d: `${s.n} · ${s.v}${V.adv ? ` · ${s.src}${s.store ? ' · ' + s.store : ''}` : ''}`, key: s.n, type: 'setting' }));
    [['Connect a server…', 'connect', 'plus'], ['Hosts and yards', 'hosts', 'grid']].forEach(a => items.push({ k: 'Go to', icn: a[2], t: a[0], d: '', key: a[1], type: 'go' }));
    const q = S.q.trim().toLowerCase();
    if (!q) return items.filter(i => i.type === 'go' || i.type === 'host');
    const score = i => { const t = i.t.toLowerCase(); if (t.startsWith(q)) return 0; if (t.includes(q)) return 1; if ((t + ' ' + i.d.toLowerCase()).includes(q)) return 2; let j = 0; for (const c of t) if (c === q[j]) j++; return j === q.length ? 3 : 9; };
    const order = ['Hosts', 'Yards', 'Sections', SETTINGS_OF, 'Go to'];
    return items.map(i => [score(i), i]).filter(x => x[0] < 9).sort((a, b) => order.indexOf(a[1].k) - order.indexOf(b[1].k) || a[0] - b[0]).map(x => x[1]).slice(0, 9);
  }
  function palette() {
    const items = paletteItems(); if (S.pi >= items.length) S.pi = Math.max(0, items.length - 1);
    let last = ''; let html = '';
    items.forEach((i, n) => {
      if (i.k !== last) { html += `<div class="psec" role="presentation">${i.k}</div>`; last = i.k; }
      html += `<button type="button" tabindex="-1" class="pitem" role="option" id="pi-${n}" aria-selected="${n === S.pi}" data-act="pick" data-arg="${n}">${ic(i.icn)}<span class="rt"><b>${i.t}</b>${i.d ? `<small>${i.d}</small>` : ''}</span><span class="keys"><span class="kbd">↵</span> Open</span></button>`;
    });
    return `<div class="ovl at-top" data-ovl><div class="palette" role="dialog" aria-modal="true" aria-label="Search"><div class="pin">${ic('search')}<input type="text" id="pal-in" data-k="pal-in" data-af role="combobox" aria-expanded="true" aria-controls="pal-list" aria-activedescendant="pi-${S.pi}" aria-label="Search hosts, yards, sections and settings" placeholder="Search hosts, yards, settings…" value="${esc(S.q)}" autocomplete="off" spellcheck="false"><span class="kbd">Esc</span></div>
      <div class="plist" id="pal-list" role="listbox" aria-label="Results">${html || '<div class="psec">Nothing matches. Try a host, yard or setting name.</div>'}</div>
      <div class="pfoot"><span><span class="kbd">↑</span> <span class="kbd">↓</span> move</span><span><span class="kbd">↵</span> open</span></div></div></div>`;
  }
  function pick(n) {
    const i = paletteItems()[n]; if (!i) return;
    if (i.type === 'yard') return open({ page: 'yard', y: i.key, tab: 'overview' });
    if (i.type === 'host') return goHost(i.key);
    if (i.type === 'tab') { const [h, t] = i.key.split('|'); return goHost(h, t); }
    if (i.type === 'setting') { open({ page: 'yard', y: WEB, tab: 'settings' }); S.set = i.key; S.overlay = 'setting'; return render(); }
    nav(i.key);
  }

  /* ---------- popovers ---------- */
  function popStyle(est) {
    const a = S.popAt || { top: 46, left: 8, right: 8, wide: 1000 };
    const top = Math.max(8, Math.min(a.top, (V.width === 'narrow' ? 724 : 664) - (est || 200)));
    return a.left < a.wide / 2 ? `left:${Math.max(6, a.left)}px;top:${top}px` : `right:${Math.max(6, a.right)}px;top:${top}px`;
  }
  function popover() {
    const item = (label, attrs) => btn(label, attrs, 'flat sm');
    const rm = 'data-act="toast" data-arg="Remove asks for confirmation; it deletes only Veranda’s saved connection." role="menuitem"';
    /* Expert actions keep their place, one click further. A command to copy shows only with advanced details on. */
    const advanced = rows => `<hr>${btn(`<span>Advanced</span>${ic(S.sub ? 'down' : 'next')}`, `data-act="sub" role="menuitem" aria-expanded="${!!S.sub}" data-k="pm-adv"`, 'flat sm spread')}${S.sub ? rows : ''}`;
    if (S.pop === 'menu') return `<div class="pop" role="menu" aria-label="Main menu" style="${popStyle(360)}"><div class="popsec">Appearance</div>${item('Follow the system', 'data-act="vtheme" data-arg="light" role="menuitem"')}${item('Light', 'data-act="vtheme" data-arg="light" role="menuitem"')}${item('Dark', 'data-act="vtheme" data-arg="dark" role="menuitem"')}<hr>
      ${btn(`<span>Show advanced details</span><span class="sw-t mini" aria-hidden="true" data-on="${V.adv}"></span>`, `data-act="adv" role="menuitemcheckbox" aria-checked="${V.adv}" data-k="pm-advsw"`, 'flat sm spread')}<hr>
      ${S.page === 'setup' ? '' : item('Set up Subyard…', 'data-act="setup" data-arg="where" role="menuitem"')}${item('Keyboard shortcuts', 'data-act="overlay" data-arg="shortcuts" role="menuitem"')}${item('About Veranda', `data-act="toast" data-arg="Veranda 0.1.0${V.adv ? ' · Yard RPC contract revision 7' : ''}" role="menuitem"`)}</div>`;
    if (S.pop === 'yard') { const f = findYard(S.y); return `<div class="pop" role="menu" aria-label="Yard actions" style="${popStyle(300)}">${item('Apply settings…', 'data-act="plan" data-arg="reconcile" role="menuitem"')}${item('Clean up…', 'data-act="plan" data-arg="cleanup" role="menuitem"')}<hr>${item('Remove yard…', 'data-act="plan" data-arg="teardown" role="menuitem"')}
      ${advanced(item('Open a terminal in this yard', `data-act="toast" data-arg="A terminal opens in yard ${f.y.name}${V.adv ? ': yard -Y ' + f.key + ' shell' : ''}" role="menuitem"`) + (V.adv ? item('Copy shell command', 'data-act="toast" data-arg="Copied: yard -Y ' + f.key + ' shell" role="menuitem"') : ''))}</div>`; }
    if (S.pop === 'host') { const h = findHost(S.h); return `<div class="pop" role="menu" aria-label="Host actions" style="${popStyle(340)}">${h.status === 'ok' ? item('Update Subyard…', 'data-act="plan" data-arg="update" role="menuitem"') : ''}${h.id === 'local' ? '' : `${item('Rename in Veranda…', 'data-act="toast" data-arg="The name is kept only in Veranda." role="menuitem"')}${item('Review server key…', (h.status === 'key' ? 'data-nav="connect-key" data-repair="1"' : 'disabled title="The key matches the one you confirmed"') + ' role="menuitem"')}${item('Remove server…', rm)}`}
      ${advanced(item('Open a terminal on this host', 'data-act="toast" data-arg="A terminal opens on ' + h.label + '" role="menuitem"') + item('Open the system monitor', 'data-act="toast" data-arg="The system monitor of ' + h.label + ' opens in a terminal" role="menuitem"') + (V.adv ? item('Copy shell command', 'data-act="toast" data-arg="Shell command copied" role="menuitem"') : ''))}</div>`; }
    if (S.pop === 'conn') return `<div class="pop" role="menu" aria-label="Connection actions" style="${popStyle()}">${item('Rename in Veranda…', 'data-act="toast" data-arg="The name is kept only in Veranda." role="menuitem"')}${item('Review server key…', 'disabled title="The key matches the one you confirmed" role="menuitem"')}${item('Remove server…', rm)}</div>`;
    if (S.pop === 'reg' || S.pop === 'regkey') return `<div class="pop" role="menu" aria-label="Actions for ${S.rg}" style="${popStyle()}">${item('Review key…', S.pop === 'regkey' ? 'data-act="plan" data-arg="regrepair" role="menuitem"' : 'disabled title="The key matches the remembered one" role="menuitem"')}${item('Copy fingerprint', 'data-act="toast" data-arg="Fingerprint copied" role="menuitem"')}<hr>${item('Remove…', 'data-act="plan" data-arg="regremove" role="menuitem"')}</div>`;
    if (S.pop === 'regself') return `<div class="pop" role="menu" aria-label="Actions for this host" style="${popStyle()}">${item('Rename this host…', 'data-act="overlay" data-arg="regrename" role="menuitem"')}${V.adv ? item('Copy HostID', 'data-act="toast" data-arg="HostID copied" role="menuitem"') : ''}</div>`;
    if (S.pop === 'peer') return `<div class="pop" role="menu" aria-label="Actions for this host" style="${popStyle()}">${item('Sync now', 'data-act="toast" data-arg="Syncing secrets…" role="menuitem"')}${item('Stop syncing by itself', 'data-act="toast" data-arg="Plan requested: sync with this host only when asked" role="menuitem"')}<hr>${item('Revoke trust…', 'data-act="plan" data-arg="untrust" role="menuitem"')}</div>`;
    if (S.pop === 'app') { const f = findYard(S.y); const a = appById(S.appId); const s = appState(f, a.id); const on = !['off', 'stopped', 'starting', 'working'].includes(s);
      return `<div class="pop" role="menu" aria-label="Actions for ${a.name}" style="${popStyle(190)}">${btn(`<span>Connect a phone or another computer…</span>${needs('RPC')}`, `data-act="overlay" data-arg="phone" role="menuitem"${on ? '' : ' disabled'}`, 'flat sm spread')}${btn(`<span>Disconnect this computer</span>${soon('0.43.0')}`, `data-act="appdisc" role="menuitem"${s === 'connected' ? '' : ' disabled'}`, 'flat sm spread')}<hr>${item('Remove from this yard…', `data-act="appplan" data-arg="${a.id}|remove" role="menuitem"${on ? '' : ' disabled'}`)}</div>`; }
    return '';
  }

  /* ---------- shared settings across hosts ----------
     One page for all hosts: which settings are shared, what each host has, and what is left to do.
     The state is always derived from what each host reports (settings.list, one session per yard);
     Veranda keeps no group of hosts of its own. A host keeps a different value either as an exception
     written for it in the repository, or by a value saved on the host only, which is "in the way". */
  const GA = 'CODING_TOOL_GIT_APPROVAL';
  const SHD = VD.shared;
  const SH0 = () => ({ tag: 'pair', view: 'list', set: GA, none: null, cells: {}, shv: {}, exp: {}, pick: null, run: null, filter: 'all', join: '', keep: {}, auto: '', clock: 31 });
  const shDef = n => VD.settings.find(x => x.n === n) || {};
  const shDesc = n => shDef(n).desc || (SHD.perHost.find(x => x[0] === n) || [n, n])[1];
  const q = t => `“${esc(t)}”`;
  const val = v => `<b class="mono">${esc(v === '' ? 'not set' : v)}</b>`;
  /* Without a scene the model follows the rest of the mockup: this computer is not connected to the repository. */
  const shNone = () => S.sh.none || hosts().filter(h => h.id === 'local' || h.fresh).map(h => h.id);
  const shAll = () => hosts().filter(h => h.status !== 'none');
  const shMembers = () => { const no = shNone(); return shAll().filter(h => !no.includes(h.id)); };
  const shShared = n => n in S.sh.shv ? S.sh.shv[n] : n in SHD.shv ? SHD.shv[n] : null;
  function shCell(n, h) {
    const c = Object.assign({}, SHD.def[n], (S.sh.cells[n] || {})[h.id]);
    if (h.status === 'offline' || h.status === 'key') c.unk = h.status;
    return c;
  }
  function shPut(n, id, patch) {
    const o = S.sh.cells[n] = Object.assign({}, S.sh.cells[n]);
    o[id] = Object.assign({}, SHD.def[n], o[id], patch);
  }
  function shKind(n, h) {
    const c = shCell(n, h), sv = shShared(n);
    if (c.unk) return 'unk';
    if (c.old) return 'old';
    if (sv === null) return c.src === 'shared' ? 'wait' : c.src === 'default' ? 'default' : c.src === 'exc' ? 'hostval' : 'ownfree';
    if (c.src === 'exc') return 'exc';
    if (c.beh || c.src === 'default') return 'wait';
    if (c.src === 'own') return 'own';
    if (c.yards && Object.keys(c.yards).length) return 'yard';
    if (c.applied === false) return 'apply';
    return 'same';
  }
  /* state glyph, short label for a table cell, sentence for the host row */
  const SHK = {
    same: ['ok', 'Shared', 'Follows the shared value'],
    exc: ['info', 'Exception', 'Keeps its own value, as an exception written in the shared settings'],
    own: ['attn', 'Own value', 'A value saved on this host hides the shared one'],
    yard: ['attn', 'Yard differs', 'One of its yards has a value of its own'],
    wait: ['wait', 'Not received', 'Has not received the newest shared settings'],
    apply: ['attn', 'Not applied', 'Received, and not applied in its yards yet'],
    unk: ['unknown', 'Unknown', 'Veranda cannot read this host now'],
    old: ['attn', 'Not known', 'The Subyard on this host does not know this setting'],
    default: ['stopped', 'Default', 'Built-in default'],
    hostval: ['info', 'Own value', 'Its own value, written for this host in the shared settings'],
    ownfree: ['info', 'Own value', 'Its own value, saved on this host only']
  };
  const shSt = (k, o) => st(SHK[k][0], Object.assign({ label: SHK[k][1] }, o));
  function shLong(n, h) {
    const k = shKind(n, h), c = shCell(n, h), sv = shShared(n);
    if (k === 'unk') return h.status === 'key' ? 'Not read: the key of this server has to be reviewed first' : `Not reachable. Last answered ${h.seen}`;
    if (k === 'old') return `Subyard ${h.engine} on this host does not know this setting. It ignores the shared value.`;
    if (k === 'own' && c.v === sv) return 'Same value, but saved on this host: it will not follow a later change';
    if (k === 'yard') { const ys = Object.keys(c.yards); return `Yard ${ys.join(', ')} has a value of its own, saved on this host`; }
    if (k === 'wait' && c.why === 'gitnet') return 'Cannot reach the Git server. It has the shared settings of 21 Dec';
    if (k === 'apply') return 'Received, and <span class="needs soon nb" style="padding:0 2px">not applied in its yards yet</span>';
    if (k === 'same' && c.applied) return 'Follows the shared value · <span class="needs soon nb" style="padding:0 2px">applied in its yards</span>';
    return SHK[k][2];
  }
  function shVerdict(n) {
    const ms = shMembers(), ks = ms.map(h => shKind(n, h)), sv = shShared(n);
    const cnt = k => ks.filter(x => x === k).length; const unk = cnt('unk');
    const tail = unk ? ` · unknown on ${unk}` : '';
    if (!ms.length) return { tone: 'stopped', k: 'none', text: 'No host is connected' };
    if (shDef(n).kind === 'file') return { tone: 'info', k: 'file', text: (sv !== null ? `Shared file on ${plural(ms.length - unk, 'host')}` : 'Each host has its own file') + ' · contents are not compared' + tail };
    if (sv === null) {
      const known = ms.filter((h, i) => ks[i] !== 'unk' && ks[i] !== 'old'); const vals = [...new Set(known.map(h => shCell(n, h).v))];
      if (vals.length > 1) return { tone: 'attn', k: 'differs', text: 'Differs: ' + vals.map(v => `${v} on ${known.filter(h => shCell(n, h).v === v).length}`).join(', ') + tail };
      if (ks.every(k => k === 'default' || k === 'unk')) return { tone: unk ? 'unknown' : 'stopped', k: 'default', text: 'Not shared · built-in default' + (ms.length > 1 ? ' on every host' : '') + tail };
      return { tone: unk ? 'unknown' : 'info', k: 'coincide', text: (ms.length > 1 ? 'Same value now, but each host keeps its own' : 'Not shared · this host keeps its own value') + tail };
    }
    const ok = cnt('same'), exc = cnt('exc'), bad = ms.length - ok - exc - unk;
    const excT = exc ? ` · ${plural(exc, 'exception')}` : '';
    if (!bad && !unk) return { tone: 'ok', k: 'same', text: `Same on ${plural(ok, 'host')}` + excT };
    if (!bad) return { tone: 'unknown', k: 'unknown', text: `Same on ${ok} of ${ms.length} hosts` + excT + tail };
    const why = [['own', 'own value in the way on'], ['yard', 'a yard differs on'], ['wait', 'not received on'], ['apply', 'not applied on'], ['old', 'not known on']].filter(x => cnt(x[0])).map(x => `${x[1]} ${cnt(x[0])}`).join(', ');
    return { tone: 'attn', k: 'part', text: `${ok} of ${ms.length} hosts follow the shared value: ${why}` + excT + tail };
  }
  const shOpenRun = r => !!r && r.steps.some(s => ['todo', 'now', 'run', 'fail'].includes(s.st));
  const shInLine = r => shMembers().filter(h => r.mode === 'each' ? r.on[h.id] && !shCell(r.n, h).unk && shCell(r.n, h).v === r.v && !Object.keys(shCell(r.n, h).yards || {}).length : ['same', 'exc', 'hostval'].includes(shKind(r.n, h))).length;
  const shTotal = r => r.mode === 'each' ? shMembers().filter(h => r.on[h.id]).length : shMembers().length;
  const shBack = () => `<div>${btn(ic('back') + ' Shared settings', 'data-act="shview" data-arg="list" data-k="sh-back"', 'sm flat')}</div>`;
  const shMarkApplied = () => soon('installed settings: 0.43.0');

  /* -- the overview: settings down, hosts across; with many hosts or a narrow window, one glyph per host -- */
  function shListPage() {
    const sh = S.sh, ms = shMembers(), cols = ms.length <= 3;
    const rows = SHD.rows.map(n => ({ n, v: shVerdict(n) }));
    const attn = r => r.v.tone === 'attn' || r.v.tone === 'unknown';
    const f = sh.filter; const list = rows.filter(r => f === 'all' || (f === 'attn' && attn(r)) || (f === 'shared' && shShared(r.n) !== null));
    const chip = (id, label, c) => `<button type="button" class="chip" data-act="shfilter" data-arg="${id}" aria-pressed="${f === id}" data-k="shf-${id}">${label} <b>${c}</b></button>`;
    const cell = (n, h) => { const k = shKind(n, h), c = shCell(n, h); const file = shDef(n).kind === 'file';
      return `<span class="shc"><span class="shv" title="${esc(c.v)}">${k === 'old' ? '–' : file ? 'file' : esc(c.v)}</span>${shSt(k)}</span>`; };
    const short = h => h.id === 'local' ? 'here' : h.label.replace(/\.example\.\w+$/, '');
    const strip = n => `<span class="shstrip${cols ? ' narrow-only' : ''}">${ms.map(h => `<span class="shgi">${shSt(shKind(n, h), { bare: true, label: `${h.label}: ${SHK[shKind(n, h)][1]}`, cls: 'shg' })}${ms.length <= 5 ? `<small>${short(h)}</small>` : ''}</span>`).join('')}</span>`;
    const head = cols && ms.length ? `<div class="brow compact shrow shhead wide-only" style="--n:${ms.length}"><span></span><span class="cap">Setting</span>${ms.map(h => `<span class="shc cap" title="${h.label}">${h.label.replace(/\.example\.\w+$/, '')}</span>`).join('')}<span></span></div>` : '';
    const row = r => `<button type="button" class="brow shrow${cols ? '' : ' nocols'}" style="--n:${cols ? ms.length : 0}" data-act="shset" data-arg="${r.n}" data-k="shr-${r.n}">${st(r.v.tone, { bare: true, label: r.v.text })}<span class="rt"><b class="wrap2">${shDesc(r.n)}</b><small>${r.v.text}</small>${strip(r.n)}</span>${cols ? ms.map(h => cell(r.n, h)).join('') : ''}${ic('next', 'dim')}</button>`;
    const off = shAll().filter(h => !ms.includes(h));
    const per = `<div class="blist">${SHD.perHost.map((x, i) => `<div class="brow compact wrapn"><span class="rt"><b class="wrap2">${x[1]}</b><small>${x[2] === 'local' ? 'Stays on each host: it cannot be kept in the shared settings' : 'Belongs to one host or one yard'}${V.adv ? ` · <span class="mono">${x[0]}</span>` : ''}</small></span><span class="rs"><span class="setval">${ms.slice(0, 4).map((h, j) => SHD.perHostVals[x[0]][j % 4]).join(' · ')}</span></span></div>`).join('')}<button type="button" class="brow compact" data-host="${(ms[0] || hosts()[0]).id}" data-tab="settings" data-k="sh-perhost">${ic('sliders')}<span class="rt"><small>These are changed in the Settings of a host or a yard.</small></span>${ic('next', 'dim')}</button></div>`;
    const cont = shOpenRun(sh.run) ? `<div class="banner warn" role="status">${st('attn', { bare: true })}<p><b>Not finished: ${q(shDesc(sh.run.n))} is in line on ${shInLine(sh.run)} of ${shTotal(sh.run)} hosts.</b> ${shLeft(sh.run)}</p>${btn('Continue', 'data-act="shview" data-arg="run" data-k="sh-cont"', 'sm suggested')}</div>` : '';
    const changed = sh.tag === 'changed' && shKind(GA, findHost('local')) === 'wait' ? `<div class="banner" role="status">${st('info', { bare: true })}<p><b>The shared settings changed after this computer last received them.</b> ${q(shDesc(GA))}: prompt became off. <span class="needs soon" style="padding:0 3px">Changed on atlas.example, today 13:05 ${soon('history: 0.43.0')}</span></p>${btn('Look at it', `data-act="shset" data-arg="${GA}" data-k="sh-chg"`, 'sm')}</div>` : '';
    const lone = off.length && ms.length ? `<div class="blist"><div class="brow wrapn">${ic('host')}<span class="rt"><b class="wrap2">${off.length === 1 ? `${off[0].label} is not connected to the shared settings` : `${off.length} hosts are not connected to the shared settings`}</b><small>A host that is not connected keeps all its settings on itself.</small></span><span class="rs">${btn('Hosts', 'data-tab="hosts" data-k="sh-tohosts"', 'sm')}</span></div></div>` : '';
    return {
      banner: cont || changed,
      body: `<div class="phead"><h1 tabindex="-1">Shared settings</h1><div class="meta"><span>What ${plural(ms.length, 'connected host')} ${ms.length === 1 ? 'has' : 'have'} for each setting that can be shared</span>${soon('descriptions: 0.43.0')}</div>
        <div class="chips" role="group" aria-label="Filter settings">${chip('all', 'All', rows.length)}${chip('attn', 'Need attention', rows.filter(attn).length)}${chip('shared', 'Shared', rows.filter(r => shShared(r.n) !== null).length)}</div></div>
      ${lone}
      <section class="group"><div class="ghead"><h2>Can be shared <span class="cap">${list.length}</span></h2></div>
        ${list.length ? `<div class="blist">${head}${list.map(row).join('')}</div>` : '<div class="ghost">No setting is in this filter.</div>'}
        <p class="cap needs soon" style="padding:4px 8px">A host’s value is what its saved settings say. “Not applied” means that a yard still runs with the old value. Veranda reads this when the page opens and after a change, because it takes a few seconds. ${shMarkApplied()}</p></section>
      <section class="group">${disc('shper', `Kept per host <span class="cap">${SHD.perHost.length} of 59</span>`, per, false)}</section>`
    };
  }
  function shLeft(r) {
    const hs = [...new Set(r.steps.filter(s => ['todo', 'now', 'fail'].includes(s.st)).map(s => s.h))].map(id => findHost(id));
    const later = [...new Set(r.steps.filter(s => s.st === 'later').map(s => s.h))].map(id => findHost(id).label);
    return (hs.length ? 'Left: ' + hs.map(h => `${h.label} (${r.steps.filter(s => s.h === h.id && s.st !== 'done').map(s => SHSTEP[s.kind][0]).join(', ')})`).join('; ') + '.' : '') + (later.length ? ` When it answers: ${later.join(', ')}.` : '');
  }

  /* -- one setting across hosts -- */
  function shSettingPage() {
    const sh = S.sh, n = sh.set, d = shDef(n), sv = shShared(n), v = shVerdict(n), ms = shMembers(), off = shAll().filter(h => !ms.includes(h));
    const file = d.kind === 'file';
    const ord = { own: 0, yard: 0, wait: 1, apply: 1, old: 2, unk: 3 };
    const sorted = ms.length > 4 ? ms.slice().sort((a, b) => (ord[shKind(n, a)] ?? 9) - (ord[shKind(n, b)] ?? 9)) : ms;
    const act = (h, k) => k === 'own' || k === 'yard' ? btn('Use shared value…', `data-act="shfix" data-arg="${h.id}" data-k="shx-${h.id}"`, 'sm')
      : k === 'wait' ? btn('Receive…', `data-act="shfix" data-arg="${h.id}" data-k="shx-${h.id}"`, 'sm')
      : k === 'apply' ? btn('Apply…', `data-act="shfix" data-arg="${h.id}" data-k="shx-${h.id}"`, 'sm')
      : k === 'old' ? btn('Update Subyard…', `data-act="shupdate" data-arg="${h.id}" data-k="shx-${h.id}"`, 'sm') : '';
    const where = (c, h) => c.src === 'shared' ? 'shared settings' : c.src === 'exc' ? 'exception of this host' : c.src === 'own' ? 'saved on this host' : 'built-in default';
    const chain = (h, c) => { const hid = h.hostId, y = h.yards[0] ? h.yards[0].name : 'default'; const yo = c.yards && c.yards[Object.keys(c.yards)[0]]; const yn = c.yards && Object.keys(c.yards)[0];
      const L = [[`Saved on this host for yard ${yn || y}`, `yards/${yn || y}/config.env`, yo && yo.src === 'own' ? yo.v : ''], ['Saved on this host', 'config.env', c.src === 'own' && c.at === 'host' ? c.v : ''], ['Saved on this host for all its yards', 'overrides/shared/config.env', c.src === 'own' && c.at === 'all' ? c.v : ''],
        [`Shared settings: yard ${yn || y} of this host`, `hosts/${hid}/yards/${yn || y}/config.env`, ''], ['Shared settings: exception of this host', `hosts/${hid}/config.env`, c.src === 'exc' ? c.v : ''], ['Shared settings: value for all hosts', 'shared/config.env', sv !== null && !c.beh ? sv : ''], ['Built-in default', '', d.d || 'not set']];
      const top = L.findIndex(l => l[2] !== '');
      return `<div class="shchain">${L.map((l, i) => `<div class="layer${l[2] === '' ? ' unset' : i > top ? ' over' : ''}">${l[2] === '' ? st('stopped', { bare: true, label: 'Not set' }) : i === top ? st('ok', { bare: true, label: 'In use' }) : st('stopped', { bare: true, label: 'Hidden by the one above' })}<span class="rt"><b>${l[0]}</b>${l[1] ? `<small class="mono">${l[1]}</small>` : ''}</span><span class="cap">${l[2] === '' ? 'not set' : i === top ? 'in use' : 'hidden'}</span><span class="val">${esc(l[2])}</span></div>`).join('')}</div>`; };
    /* settings.applied covers these settings only; about the others it says nothing. */
    const tracked = ['agent-integration', 'profiles'].includes(d.owner) || n === 'DEV_USER';
    const yards = (h, c) => h.yards.map(y => { const yo = c.yards && c.yards[y.name]; const yv = yo ? yo.v : c.v;
      const ap = d.applies !== 'yard init' ? '' : !tracked ? '' : ystate(h, y) === 'stopped' ? '<span class="cap">not compared while it is stopped</span>' : `<span class="needs soon nb" style="padding:0 2px"><span class="cap">${c.applied === false ? 'not applied' : 'applied'}</span></span>`;
      return `<div class="brow compact wrapn shyard">${ic('yard')}<span class="rt"><b>${y.name}</b><small>${yo ? 'own value, saved on this host for this yard' : where(c, h)}${ystate(h, y) !== 'running' ? ' · ' + STM[ystate(h, y)][1].toLowerCase() : ''}</small></span><span class="rs">${ap}<span class="setval">${file ? 'file' : esc(yv)}</span>${yo ? st('attn', { bare: true, label: 'Own value in the way' }) : ''}</span></div>`; }).join('');
    const hostRow = h => { const k = shKind(n, h), c = shCell(n, h), open = !!sh.exp[h.id] && k !== 'unk' && k !== 'old';
      return `<div class="brow wrapn shhost">${k === 'unk' || k === 'old' ? '<span class="hpad"></span>' : btn(ic(open ? 'down' : 'next'), `data-act="shexp" data-arg="${h.id}" aria-expanded="${open}" aria-label="${open ? 'Hide' : 'Show'} the yards of ${h.label}" data-k="she-${h.id}"`, 'flat icon sm')}${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>${shLong(n, h)}</small></span><span class="rs">${k === 'unk' ? `<span class="cap">last seen</span>` : ''}<span class="setval${k === 'unk' ? ' dim' : ''}">${k === 'old' ? '–' : file ? 'file' : esc(c.v)}</span>${shSt(k)}${act(h, k)}</span></div>${open ? `<div class="shsub">${yards(h, c)}${d.applies === 'yard init' ? `<p class="cap needs soon nb" style="margin:6px 10px 8px 2px;padding:2px 4px">${tracked ? 'Compared with the running yards when this page opened.' : 'Subyard does not report whether a yard already runs with this setting.'} ${tracked ? shMarkApplied() : ''}</p>` : ''}${V.adv ? chain(h, c) : ''}</div>` : ''}`; };
    const top = sv !== null
      ? `<div class="brow wrapn">${st(v.tone, { bare: true, label: v.text })}<span class="rt"><b class="wrap2">Shared value: ${file ? 'one file for all hosts' : val(sv)}</b><small>${v.text}</small></span><span class="rs">${file ? '' : btn('Change…', 'data-act="shmake" data-k="sh-make"', 'sm' + (v.tone === 'ok' ? '' : ' suggested'))}${btn('Stop sharing…', 'data-act="shstop" data-k="sh-stop"', 'sm')}</span></div>`
      : `<div class="brow wrapn">${st(v.tone, { bare: true, label: v.text })}<span class="rt"><b class="wrap2">Not shared: each host uses its own value</b><small>${v.text}</small></span><span class="rs">${file ? '' : btn(v.k === 'differs' ? 'Make the same…' : 'Share…', 'data-act="shmake" data-k="sh-make"', 'sm suggested')}</span></div>`;
    const fileNote = file ? `<div class="brow n7row">${cannot('Veranda cannot compare or change the contents of a file setting yet.', { mark: 'file settings: RPC', more: 'It shows only which hosts take the file from the shared settings.' })}</div>` : '';
    const chg = sh.tag === 'changed' && n === GA && shKind(n, findHost('local')) === 'wait' ? `<div class="brow wrapn needs soon">${st('info', { bare: true })}<span class="rt"><b class="wrap2">Changed on atlas.example, today 13:05: prompt became off</b><small>From the history of the shared settings. The host is the one that the change itself names.</small></span><span class="rs">${soon('history: 0.43.0')}</span></div><div class="brow wrapn"><span class="rt"><b class="wrap2">Keep the change, or take it back?</b><small>Receiving brings off to this computer. Changing the shared value back writes prompt again for every host.</small></span><span class="rs">${btn('Receive here…', 'data-act="shfix" data-arg="local" data-k="sh-recv"', 'sm')}${btn('Change back…', 'data-act="shmake" data-arg="prompt" data-k="sh-back2"', 'sm')}</span></div>` : '';
    return {
      body: `${shBack()}<div class="phead"><h1 tabindex="-1">${shDesc(n)}</h1><div class="meta"><span class="mono">${n}</span><span>takes effect ${WHEN[d.applies] || 'at once'} in each yard</span>${soon('descriptions: 0.43.0')}</div></div>
      <div class="blist">${top}${chg}${fileNote}</div>
      <section class="group"><div class="ghead"><h2>Hosts <span class="cap">${ms.length}</span></h2></div><div class="blist">${sorted.map(hostRow).join('')}</div></section>
      ${off.length ? `<section class="group"><div class="ghead"><h2>Not connected <span class="cap">${off.length}</span></h2></div><div class="blist">${off.map(h => { const c = shCell(n, h); return `<div class="brow wrapn"><span class="hpad"></span>${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>Keeps its settings on itself. It does not receive the shared value.</small></span><span class="rs"><span class="setval">${file ? 'file' : esc(c.v)}</span>${btn('Connect…', `data-act="shjoin" data-arg="${h.id}" data-k="shj-${h.id}"`, 'sm')}</span></div>`; }).join('')}</div></section>` : ''}
      ${d.applies === 'yard init' && n === GA ? '<p class="cap" style="padding:0 4px">Coding tool sessions that are already open keep the old rule until they are restarted.</p>' : ''}`
    };
  }

  /* -- hosts of the shared settings: who is connected, who is not, who cannot be read -- */
  function shHostsPage() {
    const sh = S.sh, ms = shMembers(), all = hosts();
    const beh = h => SHD.rows.some(n => shKind(n, h) === 'wait');
    const row = h => {
      if (h.status === 'none') return `<div class="brow wrapn">${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>Subyard is not on this computer, so it has no settings to share.</small></span></div>`;
      if (h.status === 'offline' || h.status === 'key') return `<div class="brow wrapn">${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>${h.status === 'key' ? 'Not read: the key of this server has to be reviewed first.' : `Not reachable. Last answered ${h.seen}. It is shown as unknown in every setting.`}</small></span><span class="rs">${st(h.status)}${h.status === 'key' ? btn('Review key', 'data-nav="err-key"', 'sm') : ''}</span></div>`;
      if (!ms.includes(h)) return `<div class="brow wrapn">${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>Not connected. It keeps all its settings on itself.</small></span><span class="rs">${st('none', { label: 'Not connected' })}${btn('Connect…', `data-act="shjoin" data-arg="${h.id}" data-k="shj-${h.id}"`, 'sm suggested')}</span></div>`;
      const net = SHD.rows.some(n => shCell(n, h).why === 'gitnet');
      const old = SHD.rows.some(n => shCell(n, h).old);
      const small = net ? 'Cannot reach the Git server. It has the shared settings of 21 Dec.' : beh(h) ? 'Has not received the newest shared settings.' : `Has the shared settings as of the last look, today 09:12.${old ? ` Subyard ${h.engine}: one shared setting is not known to it.` : ''}`;
      return `<button type="button" class="brow wrapn" data-host="${h.id}" data-tab="repo" data-k="shh-${h.id}">${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>${small}</small></span><span class="rs">${net || beh(h) ? st('wait', { label: 'Not received' }) : st('ok', { label: 'Up to date' })}${ic('next', 'dim')}</span></button>`;
    };
    return {
      body: `<div class="phead"><h1 tabindex="-1">Hosts</h1><div class="meta"><span>Which hosts follow the shared settings</span></div></div>
      <div class="blist">${all.map(row).join('')}</div>
      <div class="blist"><div class="brow compact wrapn needs soon"><span class="rt"><small>“Up to date” is as of each host’s last look at the Git server. Checking now asks the Git server from every host and changes nothing.</small></span><span class="rs">${soon('online fetch: 0.43.0')}${btn(ic('refresh') + ' Check now', 'data-act="toast" data-arg="Looked again from every reachable host" data-k="sh-check"', 'sm')}</span></div></div>
      <section class="group">${disc('shrepo', 'Where the shared settings are kept', `<div class="blist"><dl class="facts"><dt>Repository</dt><dd class="mono">${SHD.repo}</dd><dt>Contains</dt><dd>settings only, never secrets</dd><dt>Updates</dt><dd>only when you ask, host by host</dd>${V.adv ? '<dt>Layout</dt><dd><span class="mono">shared/</span> for all hosts, <span class="mono">hosts/&lt;HostID&gt;/</span> for one</dd>' : ''}</dl></div>`, V.adv)}</section>`
    };
  }
  /* nothing is shared yet */
  function shFirstPage() {
    const n = shAll().length;
    return {
      body: `<div class="status"><span class="big">${ic('layers')}</span><h1 tabindex="-1">Keep the same settings on several hosts</h1><p>Choose which settings are shared. Veranda then shows every host side by side, tells you where one differs, and brings them in line.</p><p>The shared settings live in a private Git repository of yours. Secrets are never in it.</p><div class="acts">${btn('Set up shared settings…', 'data-act="shsetup" data-k="sh-setup"', 'suggested pill')}</div><p class="cap">${plural(n, 'host')} in Veranda · none is connected to shared settings</p></div>`
    };
  }

  /* -- one operation over several hosts: a list of what is left, host by host -- */
  const SHSTEP = {
    start: ['start the shared settings'], join: ['connect'], pin: ['keep its value'], write: ['save the shared value'], unshare: ['stop sharing'], sethost: ['save its value'],
    recv: ['receive'], unset: ['remove its own value'], unexc: ['remove its exception'], unsety: ['remove a yard’s own value'], apply: ['apply in yards']
  };
  /* What a save says when it also receives: who saved before it, and whether a value in force changes. */
  const shPull = s => !s.pull ? '' : ` Receives first what ${s.by ? findHost(s.by).label + ' has just saved' : 'is new'}, in the same plan.${s.quiet ? ' That changes no value in force here.' : ''}`;
  function shStepText(r, s) { const x = shStepBase(r, s); return [x[0], x[1] + shPull(s)]; }
  function shStepBase(r, s) {
    const h = findHost(s.h), n = r.n;
    switch (s.kind) {
      case 'start': return ['Start the shared settings in the repository', `${h.label} connects first and creates the empty list.`];
      case 'join': return ['Connect to the shared settings', 'Values saved on the host keep winning, so nothing changes on it yet.'];
      case 'pin': return r.mode === 'stop' ? [`Keep ${s.v} here as its own value`, `Written for ${h.label} only, so that it keeps the value when the shared one is removed.`]
        : [`Keep ${s.v || 'the built-in default'} here as an exception`, `Written for ${h.label} only, so that it does not take the shared value.`];
      case 'write': return [`Save ${r.v} as the shared value`, `${h.label} writes it once and sends it to the Git server. No other host changes yet.`];
      case 'unshare': return ['Take the setting out of the shared settings', `${h.label} writes the change once and sends it to the Git server.`];
      case 'sethost': return [`Save ${r.v} for this host`, 'Kept for this host only. Other hosts are not affected.'];
      case 'recv': return ['Receive the shared settings', 'Asks the Git server from this host and takes the newest shared settings.'];
      case 'unset': return ['Remove the value saved on this host', r.mode === 'each' ? `It is ${s.v} and hides the value written for this host.` : `It is ${s.v} and hides the shared one. Afterwards the shared value is used.`];
      case 'unexc': return ['Remove the exception of this host', `It is ${s.v}. Afterwards the shared value is used.`];
      case 'unsety': return [`Remove the value saved for yard ${s.y}`, `It is ${s.v} and hides the shared one in that yard.`];
      default: return [`Apply in ${s.ys.length === 1 ? 'yard ' + s.ys[0] : plural(s.ys.length, 'yard') + ': ' + s.ys.join(', ')}`, n === GA ? 'Coding tool sessions that are already open keep the old rule until they are restarted.' : 'Running yards keep the old value until this step.'];
    }
  }
  function shBuild() {
    const sh = S.sh, n = sh.set, p = sh.pick, ms = shMembers(), steps = [];
    const add = (h, kind, o) => steps.push(Object.assign({ h: h.id, kind, st: 'todo' }, o));
    const up = h => !shCell(n, h).unk;
    if (p.mode === 'setup') {
      const on = shAll().filter(h => p.on[h.id]); on.forEach((h, i) => add(h, i ? 'join' : 'start', h.status === 'ok' ? {} : { st: 'later' }));
      sh.run = { n: '', v: '', mode: 'setup', steps, writer: on[0] ? on[0].id : '', on: p.on }; return shNext();
    }
    const chosen = ms.filter(h => p.on[h.id] && !shCell(n, h).old), rest = ms.filter(h => !chosen.includes(h));
    /* A host can save to the shared settings only when it has the newest ones, and every save leaves the
       other hosts one change behind. So a host that saves after another host receives in the same plan. */
    const behind = new Set(ms.filter(h => up(h) && shCell(n, h).beh).map(h => h.id)); let last = null;
    const live = o => !(o && o.st === 'later');
    const recv = (h, o) => { add(h, 'recv', o); if (live(o)) behind.delete(h.id); };
    const gitw = (h, kind, o) => {
      const pull = live(o) && behind.has(h.id); if (pull) behind.delete(h.id);
      add(h, kind, pull ? Object.assign({ pull, quiet: !shCell(n, h).beh, by: last }, o) : o);
      if (live(o)) { ms.forEach(m => { if (m !== h) behind.add(m.id); }); last = h.id; }
    };
    /* The shared value is saved by a host that needs no receive for it, this computer first. */
    const cand = l => l.find(h => h.id === 'local' && up(h) && !behind.has(h.id)) || l.find(h => up(h) && !behind.has(h.id)) || l.find(h => h.id === 'local' && up(h)) || l.find(up);
    const writer = cand(chosen) || cand(ms);
    if (!writer) { sh.run = { n, v: p.v, mode: 'share', steps: [], writer: '', on: p.on }; return; }
    const dv = shDef(n).d || '', init = shDef(n).applies === 'yard init';
    const yardsOf = (h, c, target) => (c.applied === false ? h.yards : h.yards.filter(y => (c.yards && c.yards[y.name] ? c.yards[y.name].v : c.v) !== target)).filter(y => ystate(h, y) !== 'stopped').map(y => y.name);
    if (p.mode === 'stop') {
      const keep = p.stop === 'keep'; let un = writer;
      if (keep) {
        /* Each host first writes the value as its own. This computer goes last: the host that saved last
           has the newest shared settings and removes the shared value without receiving again. */
        const pins = ms.filter(h => shCell(n, h).src === 'shared' && !shCell(n, h).old);
        const ord = pins.filter(h => !up(h)).concat(pins.filter(h => up(h) && h.id !== 'local'), pins.filter(h => up(h) && h.id === 'local'));
        ord.forEach(h => gitw(h, 'pin', Object.assign({ v: shCell(n, h).v }, up(h) ? {} : { st: 'later' })));
        un = ord.filter(up).pop() || writer;
      }
      gitw(un, 'unshare');
      /* Keeping: the other hosts need no receive, their own value is in force either way. */
      if (!keep) [un].concat(ms.filter(h => h !== un)).forEach(h => { const c = shCell(n, h), lt = up(h) ? {} : { st: 'later' }; if (c.src !== 'shared') return;
        if (h !== un) recv(h, lt); const ys = yardsOf(h, c, dv); if (ys.length && init) add(h, 'apply', Object.assign({ ys }, lt)); });
      sh.run = { n, v: keep ? '' : dv, mode: 'stop', keep, steps, writer: un.id, on: p.on }; return shNext();
    }
    const share = p.later === 'get' || !rest.length, need = shShared(n) !== p.v;
    if (share && need) {
      /* Exceptions of the hosts that are not chosen come first: their value in force never changes. */
      rest.forEach(h => { const c = shCell(n, h); if (c.old) return; if (c.unk) add(h, 'pin', { st: 'later', v: c.v }); else if (c.src === 'default' || c.src === 'shared') gitw(h, 'pin', { v: c.v }); });
      gitw(writer, 'write', { v: p.v });
    }
    [writer].concat(chosen.filter(h => h !== writer)).filter(h => chosen.includes(h)).forEach(h => {
      const c = shCell(n, h), lt = c.unk ? { st: 'later' } : {}, hasY = c.yards && Object.keys(c.yards).length;
      if (!share) {
        if (c.src === 'own' && c.v === p.v && !hasY) return;
        gitw(h, 'sethost', Object.assign({ v: p.v }, lt));
        if (c.src === 'own') add(h, 'unset', Object.assign({ v: c.v }, lt));
      } else {
        if (!live(lt) ? need : behind.has(h.id) && (c.beh || (need && h !== writer))) recv(h, lt);
        if (c.src === 'own') add(h, 'unset', Object.assign({ v: c.v }, lt));
        if (c.src === 'exc') gitw(h, 'unexc', Object.assign({ v: c.v }, lt));
        Object.keys(c.yards || {}).forEach(y => add(h, 'unsety', Object.assign({ y, v: c.yards[y].v }, lt)));
      }
      const ys = yardsOf(h, c, p.v);
      if (ys.length && init) add(h, 'apply', Object.assign({ ys }, lt));
    });
    sh.run = { n, v: p.v, mode: share ? 'share' : 'each', steps, writer: writer.id, on: p.on };
    shNext();
  }
  /* An exception that could not be written holds back the shared value: otherwise that host would take it. */
  const shHeld = r => !!r && r.steps.some(s => s.kind === 'pin' && s.st === 'fail') && r.steps.some(s => (s.kind === 'write' || s.kind === 'unshare') && s.st !== 'done');
  /* The next step whose turn it is. A failed step stops its own host only; a failed write stops everything. */
  function shNext() {
    const r = S.sh.run; if (!r || r.steps.some(s => s.st === 'now' || s.st === 'run')) return;
    if (r.steps.some(s => ['write', 'unshare', 'start'].includes(s.kind) && s.st === 'fail')) return;
    if (shHeld(r)) return;
    const bad = new Set(r.steps.filter(s => s.st === 'fail' || s.st === 'later').map(s => s.h));
    const nx = r.steps.find(s => s.st === 'todo' && !bad.has(s.h));
    if (nx) nx.st = 'now';
  }
  /* What a finished step changed, as the host reports it when it is read back. */
  function shEffect(s) {
    const sh = S.sh, r = sh.run, n = r.n, h = findHost(s.h); const t = `today 14:${sh.clock++}`;
    if (r.mode === 'setup') { sh.none = shNone().filter(x => x !== s.h); s.res = s.kind === 'start' ? `${h.label} answered ${t}: connected, the shared settings are empty` : `${h.label} answered ${t}: connected, no value of its own changed`; return; }
    const c = shCell(n, h), dv = shDef(n).d || '';
    const follow = v => ({ src: r.mode === 'stop' ? 'default' : 'shared', v, at: '', beh: false, applied: c.v === v ? c.applied : false });
    if (s.kind === 'write' || s.kind === 'unshare') {
      sh.shv = Object.assign({}, sh.shv, { [n]: s.kind === 'write' ? r.v : null });
      shMembers().forEach(m => { if (m.id !== s.h) shPut(n, m.id, { beh: true }); });
      if (s.kind === 'write' ? (c.src === 'default' || c.src === 'shared') : c.src === 'shared') shPut(n, s.h, follow(s.kind === 'write' ? r.v : dv)); else shPut(n, s.h, { beh: false });
      s.res = s.kind === 'write' ? `Read back from ${h.label} ${t}: the shared settings have ${r.v}` : `Read back from ${h.label} ${t}: the setting is no longer shared`;
    } else if (s.kind === 'recv') {
      const cur = shShared(n), takes = c.src === 'default' || c.src === 'shared';
      if (takes && cur !== null) shPut(n, s.h, { src: 'shared', v: cur, at: '', beh: false, applied: c.v === cur ? c.applied : false });
      else if (takes && c.src === 'shared') shPut(n, s.h, { src: 'default', v: dv, at: '', beh: false, applied: c.v === dv ? c.applied : false });
      else shPut(n, s.h, { beh: false });
      const now = shCell(n, h).v;
      s.res = `Read back ${t}: ${h.label} has the newest shared settings · value in force ${now === c.v ? 'still ' + now : now}`;
    } else if (s.kind === 'unset' || s.kind === 'unexc') { shPut(n, s.h, follow(r.v)); s.res = `Read back ${t}: ${r.v}, from the shared settings`; }
    else if (s.kind === 'unsety') { const ys = Object.assign({}, c.yards); const was = ys[s.y]; delete ys[s.y]; shPut(n, s.h, { yards: ys, applied: was && was.v !== r.v ? false : c.applied }); s.res = `Read back ${t}: yard ${s.y} uses ${r.v}, from the shared settings`; }
    else if (s.kind === 'apply') { shPut(n, s.h, { applied: true, appliedAt: t }); s.res = `${h.label} confirmed ${t}: applied in ${s.ys.length} of ${plural(s.ys.length, 'yard')}`; }
    else if (s.kind === 'pin') { shPut(n, s.h, { src: 'exc', beh: false }); s.res = `Read back ${t}: ${c.v}, as ${r.mode === 'stop' ? 'the own value' : 'the exception'} of ${h.label}`; }
    else if (s.kind === 'sethost') { shPut(n, s.h, { src: 'exc', v: r.v, beh: false, applied: c.v === r.v ? c.applied : false }); s.res = `Read back ${t}: ${r.v}, kept for ${h.label}`; }
  }
  const shCur = () => S.sh && S.sh.run ? S.sh.run.steps.find(s => s.st === 'now' || s.st === 'run') : null;
  function shStepEnd() { const s = shCur(); if (!s) return; s.st = 'done'; shEffect(s); shNext(); S.id = sceneFor(); }
  /* What a receive does to this setting on this host, in one sentence. */
  function shRecvLine(s, h, D) {
    const n = S.sh.run.n, c = shCell(n, h), cur = shShared(n), dv = shDef(n).d || 'the built-in default';
    if (c.src !== 'default' && c.src !== 'shared') return `${D} stays ${c.v} on ${placeOf(h)}: its own value hides the shared one.`;
    if (cur === null) return c.src === 'shared' ? `1 value changes: ${D} is no longer shared and goes back to ${dv}.` : `${D} stays ${c.v}.`;
    return c.v === cur ? `${D} stays ${cur}.` : `1 value changes: ${D} becomes ${cur}.`;
  }
  /* The plan of the step whose turn it is: made by the host it belongs to. */
  function shPlan() {
    const s = shCur(); if (!s) return SHNOP();
    const r = S.sh.run, n = r.n, h = findHost(s.h), D = n ? q(shDesc(n)) : '', hid = h.hostId, at = placeOf(h);
    const newer = s.pull ? 'Receives first what other hosts have saved. The steps list it.' : 'The plan has checked with the Git server that nothing newer is waiting.';
    const gitW = (path, a, b) => [...(s.pull ? [['config.sync.receive.1', 'shared settings on this host', '4f2a91c', 'the newest commit', 'clean checkout, fast-forward only', 'checkout HEAD equals the fetched upstream']] : []), ['config.write', `git/${path}/${n}`, a, b, 'checkout clean and at upstream', 'read the persistent target and compare the approved content fingerprint'], ['config.push', 'origin/main', '4f2a91c', 'one new commit', 'upstream did not move', 'remote head equals the pushed commit']];
    const loc = (path, a) => [['config.write', `${path}/${n}`, a, 'unset', 'setting still matches the reviewed value', 'read the persistent target and compare the approved content fingerprint']];
    const git = { tags: ['bounded-write', 'reversible', 'external-system'], ch: 'the shared settings, on the Git server' };
    const P2 = {
      start: Object.assign({ title: `Start the shared settings from ${at}?`, cons: [`Copies the empty repository ${SHD.repo} to ${at} and creates the list of shared settings in it.`, `Registers ${at} in it as “${hid}”.`, 'No setting changes: nothing is shared yet.'], steps: [['sync.connect', 'checkout', 'absent', 'clone at origin/main, first commit', 'empty remote, credential-free URL', 'registered path points at the validated checkout'], ['sync.cache', 'Git settings cache', 'absent', 'generation 1', 'candidate passes source validation', 'native rebuild proves the approved content and ownership are converged']], ok: 'Start', work: `Starting the shared settings from ${h.label}…`, done: `${h.label} is connected to the shared settings` }, git),
      join: { title: `Connect ${at} to the shared settings?`, tags: ['bounded-write', 'reversible', 'local-metadata', 'external-system'], ch: `saved settings of ${at}`, cons: [`Copies the repository ${SHD.repo} to ${at}.`, `Registers ${at} in it as “${hid}”.`, 'Values saved on the host itself keep precedence.'], steps: [['sync.connect', 'checkout', 'absent', 'clone at origin/main', 'empty destination, credential-free URL', 'registered path points at the validated checkout'], ['sync.cache', 'Git settings cache', 'absent', 'generation 1', 'candidate passes source validation', 'native rebuild proves the approved content and ownership are converged']], ok: 'Connect', work: `Connecting ${h.label}…`, done: `${h.label} is connected to the shared settings` },
      write: Object.assign({ title: `Save ${r.v} as the shared value of ${D}?`, cons: [`Saves ${r.v} for all connected hosts and sends it to the Git server.`, newer, 'No other host changes until it receives the shared settings.'], steps: gitW('shared', shShared(n) === null ? 'unset' : shShared(n), r.v), ok: 'Save and share', work: `Saving the shared value from ${h.label}…`, done: `The shared settings have ${r.v} for ${D}` }, git),
      unshare: Object.assign({ title: `Take ${D} out of the shared settings?`, cons: ['Removes the value for all hosts and sends the change to the Git server.', newer, r.keep ? 'Every host has written its own value first, so no value in force changes.' : `Each host falls back to the built-in default when it receives the change.`], steps: gitW('shared', shShared(n) || '', 'unset'), ok: 'Stop sharing', work: `Removing the shared value from ${h.label}…`, done: `${D} is no longer shared` }, git),
      pin: Object.assign({ title: `Keep ${s.v} on ${at} as ${r.mode === 'stop' ? 'its own value' : 'an exception'}?`, cons: [`Writes ${s.v} for ${at} only, in the shared settings, and sends it to the Git server.`, r.mode === 'stop' ? `${h.label} keeps ${s.v} when the shared value is removed.` : `${h.label} keeps ${s.v} whatever the shared value becomes.`, 'The value in force does not change.', newer], steps: gitW(`hosts/${hid}`, 'unset', s.v), ok: r.mode === 'stop' ? 'Keep value' : 'Keep as exception', work: `Writing the value of ${h.label}…`, done: `${h.label} keeps ${s.v} as ${r.mode === 'stop' ? 'its own value' : 'its exception'}` }, git),
      sethost: Object.assign({ title: `Save ${r.v} for ${at}?`, cons: [`Writes ${r.v} for ${at} only, in the shared settings, and sends it to the Git server.`, newer, 'Other hosts are not affected.'], steps: gitW(`hosts/${hid}`, 'unset', r.v), ok: 'Save for this host', work: `Saving the value of ${h.label}…`, done: `${h.label} has ${r.v}` }, git),
      recv: { title: `Receive the shared settings on ${at}?`, tags: ['bounded-write', 'reversible', 'local-metadata'], ch: `saved settings of ${at}`, cons: [`Brings ${at} to the shared settings of today 14:${S.sh.clock - 1}. It takes everything that is new in them, not only this setting.`, shRecvLine(s, h, D), 'Values saved on the host itself keep precedence.'], steps: [['sync.checkout', 'checkout main', '4f2a91c', 'c7e19b4', 'clean checkout, exact upstream, fast-forward only', 'checkout HEAD equals the fetched upstream'], ['sync.cache', 'Git settings cache', 'generation 18', 'generation 19', 'candidate passes source validation', 'native rebuild proves the approved content and ownership are converged']], ok: 'Receive', work: `${h.label} receives the shared settings…`, done: `${h.label} has the newest shared settings` },
      unset: { title: `Remove the value of ${D} saved on ${at}?`, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: [`Removes ${s.v}, saved on ${at}. It hides the shared one.`, `${h.label} then uses ${r.v} from the shared settings.`], steps: loc(hid, s.v), ok: 'Remove value', done: `${h.label} uses the shared value of ${D}` },
      unexc: Object.assign({ title: `Remove the exception of ${at} for ${D}?`, cons: [`Removes ${s.v}, written for ${at} only, and sends the change to the Git server.`, `${h.label} then uses ${r.v} from the shared settings.`], steps: gitW(`hosts/${hid}`, s.v, 'unset'), ok: 'Remove exception', work: `Removing the exception of ${h.label}…`, done: `${h.label} uses the shared value of ${D}` }, git),
      unsety: { title: `Remove the value of ${D} saved for yard ${s.y}?`, tags: ['bounded-write', 'reversible', 'local-metadata'], cons: [`Removes ${s.v}, saved on ${at} for yard ${s.y}. It hides the shared one in that yard.`, `Yard ${s.y} then uses ${r.v} from the shared settings.`], steps: loc(`${hid}/${s.y}`, s.v), ok: 'Remove value', done: `Yard ${s.y} uses the shared value of ${D}` },
      apply: { title: `Apply settings in ${s.ys ? (s.ys.length === 1 ? 'yard ' + s.ys[0] : plural(s.ys.length, 'yard')) : 'the yards'} of ${at}?`, tags: ['mutation', 'recreatable', 'yard-runtime'], root: 'maybe', rootFor: `apply settings in the yards of ${at}`, ch: s.ys && s.ys.length > 1 ? plural(s.ys.length, 'yard') : 'this yard', multi: s.ys && s.ys.length > 1 ? s.ys.length : 0,
        cons: [`Applies ${D}: ${r.v || shDef(n).d} in ${(s.ys || []).length > 1 ? 'yards ' + (s.ys || []).join(', ') : 'yard ' + (s.ys || [])[0]}.`, 'Applying settings applies everything that waits in a yard, not only this setting. The steps below list it.'].concat((s.ys || []).length > 1 ? ['One plan per yard, shown together here. They run one after another.'] : [], n === GA ? ['Coding tool sessions that are already open keep the old rule until they are restarted.'] : []),
        steps: (s.ys || []).map(y => ['init', `${hid}/${y}`, 'changes required', 'converged', 'yard running', 'recorded inputs equal desired settings']), ok: (s.ys || []).length > 1 ? `Apply in ${s.ys.length} yards` : 'Apply settings', work: `Applying settings in the yards of ${h.label}…`, done: `${D} is applied in the yards of ${h.label}` }
    };
    const d = P2[s.kind];
    return Object.assign(d, { from: h.label, host: h, begin: () => { s.st = 'run'; }, end: shStepEnd });
  }
  function shRunPage() {
    const sh = S.sh, r = sh.run; if (!r) return shListPage();
    const setup = r.mode === 'setup', ms = setup ? shAll().filter(h => r.on[h.id]) : shMembers();
    const ids = [...new Set(r.steps.map(s => s.h))]; const open = shOpenRun(r), later = r.steps.some(s => s.st === 'later');
    const inl = setup ? r.steps.filter(s => s.st === 'done').length : shInLine(r), tot = setup ? r.steps.length : shTotal(r);
    const why = s => s.why === 'gitauth' ? `<div class="brow wrapn shfail"><span class="hpad"></span><span class="rt"><b class="wrap2">${findHost(s.h).label} could not receive the shared settings from the Git server.</b><small>Nothing changed on ${findHost(s.h).label}. Its yards keep the value they had. The other hosts are not affected.</small></span></div>
        <div class="brow compact wrapn needs soon"><span class="hpad"></span><span class="rt"><small>Why: it could not sign in. Its key for the Git server is locked with a passphrase.</small></span><span class="rs">${soon('reason: 0.43.0')}</span></div>
        <div class="brow compact wrapn needs"><span class="hpad"></span><span class="rt"><small>Unlock that key from here for this one step.</small></span><span class="rs">${needs('passphrase intake: RPC')}${btn('Unlock…', 'disabled', 'sm')}</span></div>` : '';
    const line = s => { const t = shStepText(r, s); const i = r.steps.indexOf(s);
      const g = s.st === 'done' ? st('ok', { bare: true, label: 'Done' }) : s.st === 'run' ? st('busy', { bare: true, label: 'In progress' }) : s.st === 'fail' ? st('error', { bare: true, label: 'Failed' }) : s.st === 'later' ? st('offline', { bare: true, label: 'When the host answers' }) : st('stopped', { bare: true, label: s.st === 'now' ? 'Next' : 'Waiting' });
      const b = s.st === 'now' ? btn('Review plan…', `data-act="shplan" data-k="sh-plan"`, 'sm suggested') : s.st === 'fail' ? btn('Try again…', `data-act="shretry" data-arg="${i}" data-k="sh-retry"`, 'sm suggested') : s.st === 'later' ? '<span class="cap">when it answers</span>' : s.st === 'todo' ? '<span class="cap">waiting</span>' : '';
      return `<div class="brow wrapn${s.st === 'done' ? ' compact' : ''}">${g}<span class="rt"><b class="wrap2${s.st === 'todo' || s.st === 'later' ? ' dim' : ''}">${t[0]}</b><small>${s.st === 'done' ? s.res : t[1]}</small></span><span class="rs">${b}</span></div>${s.st === 'fail' ? why(s) : ''}`; };
    const group = id => { const h = findHost(id), ss = r.steps.filter(s => s.h === id); const k = setup ? '' : shKind(r.n, h);
      const hs = ss.some(s => s.st === 'fail') ? st('error', { label: 'Stopped at a step' }) : ss.some(s => s.st === 'later') ? st('offline', { label: 'Not reachable' }) : ss.every(s => s.st === 'done') ? (setup ? st('ok', { label: 'Connected' }) : shSt(k)) : st('stopped', { label: `${ss.filter(s => s.st === 'done').length} of ${ss.length} done` });
      const still = !setup && ss.every(s => s.st === 'done') && !ss.some(s => s.kind === 'apply') && r.mode !== 'stop' && shDef(r.n).applies === 'yard init' && k === 'same' ? `<div class="brow compact">${st('info', { bare: true })}<span class="rt"><small>Nothing to apply in its yards: the value in force did not change.</small></span></div>` : '';
      return `<section class="group"><div class="ghead"><h2>${ic(hicon(h))} ${h.label}</h2>${hs}</div><div class="blist">${ss.map(line).join('')}${still}</div></section>`; };
    const sum = setup ? (open ? `${inl} of ${tot} hosts connected` : `${plural(inl, 'host')} connected to the shared settings`)
      : r.mode === 'stop' ? (open ? 'Stopping to share this setting' : 'No longer shared')
      : `In line: ${inl} of ${tot} hosts`;
    const tone = open ? (r.steps.some(s => s.st === 'fail') ? 'attn' : 'busy') : later ? 'unknown' : 'ok';
    const sub = shHeld(r) ? 'A host could not write its own value. The shared value stays as it is until that step works: otherwise the host would lose its value.' : r.steps.some(s => s.st === 'fail') ? 'One host stopped at a step. The others went on. What is left stays here and in the overview.' : open ? 'Each host shows its own plan before it changes anything.' : later ? 'The rest is done when the unreachable host answers. It shows as unknown until Veranda has read it.' : setup ? 'Nothing is shared yet. Choose what to share in the overview.' : 'Every host was read back after its last step.' + (r.n === GA && r.steps.some(s => s.kind === 'apply') ? ' Coding tool sessions that were already open keep the old rule until they are restarted.' : '');
    return {
      body: `${shBack()}<div class="phead"><h1 tabindex="-1">${setup ? 'Setting up shared settings' : r.mode === 'stop' ? `Stop sharing ${q(shDesc(r.n))}` : shDesc(r.n)}</h1><div class="meta">${setup ? `<span class="mono">${SHD.repo}</span>` : r.mode === 'stop' ? `<span>${r.keep ? 'each host keeps the value it has' : 'each host goes back to the built-in default'}</span>` : `<span>${open ? 'Bringing hosts in line' : 'Hosts brought in line'}</span><span>${r.mode === 'each' ? 'value for each chosen host' : 'shared value'}: ${val(r.v)}</span>`}</div></div>
      <div class="blist"><div class="brow wrapn">${tone === 'busy' ? st('stopped', { bare: true, label: 'In progress' }) : st(tone, { bare: true })}<span class="rt"><b class="wrap2">${sum}</b><small>${sub}</small></span><span class="rs">${open ? '' : btn(setup ? 'Choose what to share' : 'Done', `data-act="shfinish" data-k="sh-finish"`, 'sm suggested')}</span></div></div>
      ${ids.map(group).join('')}
      <p class="cap" style="padding:0 4px">${r.steps.length ? `${r.steps.filter(s => s.st === 'done').length} of ${plural(r.steps.filter(s => s.st !== 'later').length, 'step')} done. ` : ''}You can leave this page. Veranda works out what is left from what each host reports, so the list is the same after a restart.</p>`
    };
  }
  P.shared = function () {
    if (!S.sh) S.sh = SH0();
    const sh = S.sh, first = !shMembers().length && sh.view !== 'run';
    const sub = sh.view === 'run' || sh.view === 'setting';
    const pg = first ? shFirstPage() : sh.view === 'run' ? shRunPage() : sh.view === 'setting' ? shSettingPage() : S.tab === 'hosts' ? shHostsPage() : shListPage();
    const mark = SHD.rows.some(n => shVerdict(n).tone === 'attn') ? 'attn' : '';
    return Object.assign(pg, { title: 'Shared settings', sub: first ? '' : `${plural(shMembers().length, 'host')} connected`, tabs: first || sub ? null : [{ id: 'settings', t: 'Settings', i: 'sliders', mark, mt: 'A setting needs attention' }, { id: 'hosts', t: 'Hosts', i: 'host' }] });
  };

  /* -- dialogs of the shared settings -- */
  function shPickInit(v) {
    const n = S.sh.set, ms = shMembers(), sv = shShared(n);
    const found = ms.filter(h => !shCell(n, h).unk && !shCell(n, h).old).map(h => shCell(n, h).v);
    const on = {}; ms.forEach(h => { on[h.id] = !shCell(n, h).old; });
    S.sh.pick = { v: v || (sv !== null ? sv : found.find(x => x !== (shDef(n).d || '')) || found[0] || ''), on, later: 'get', mode: 'share', stop: 'keep' };
  }
  const ckb = (on, attrs, dis) => `<button type="button" class="ck" role="checkbox" aria-checked="${!!on}" ${attrs}${dis ? ' disabled' : ''}>${ic('check')}</button>`;
  const rad = (name, on, attrs, title, sub) => `<label class="brow compact wrapn radio" ${attrs}><input type="radio" name="${name}"${on ? ' checked' : ''}><span class="rt"><b class="wrap2">${title}</b>${sub ? `<small>${sub}</small>` : ''}</span></label>`;
  function shOverlay() {
    const sh = S.sh, o = S.overlay, n = sh.set, d = shDef(n), p = sh.pick, ms = shMembers();
    if (o === 'shmake') {
      const known = ms.filter(h => !shCell(n, h).unk && !shCell(n, h).old);
      const vals = [...new Set(known.map(h => shCell(n, h).v).concat(d.en || []))];
      const whoHas = v => { const hs = known.filter(h => shCell(n, h).v === v).map(h => h.label); return hs.length ? 'now on ' + hs.join(', ') : 'on no host now'; };
      const rest = ms.filter(h => !p.on[h.id]);
      const will = h => { const c = shCell(n, h); if (c.old) return `Subyard ${h.engine} there does not know this setting. Update it first.`;
        if (!p.on[h.id]) return c.unk ? 'not chosen · cannot be read now' : `not chosen · keeps ${c.v}`;
        if (c.unk) return `cannot be read now · done when it answers`;
        return c.v === p.v ? (c.src === 'shared' ? 'follows the shared value already' : `has ${c.v} already, ${c.src === 'own' ? 'saved on this host' : c.src === 'exc' ? 'as its exception' : 'by default'}`) : `now ${c.v} · becomes ${p.v}`; };
      return dlg(`Make ${q(d.desc)} the same`, 'Choose the value and the hosts. Nothing changes until you have reviewed it.',
        `<div><h3>Value</h3><div class="blist">${vals.map(v => rad('shv', p.v === v, `data-act="shval" data-arg="${esc(v)}" data-k="shv-${esc(v)}"`, `<span class="mono">${esc(v)}</span>${v === d.d ? ' <span class="cap">built-in default</span>' : ''}`, whoHas(v))).join('')}</div></div>
        <div><h3>Hosts</h3><div class="blist">${ms.map(h => `<div class="brow compact wrapn shpick">${ckb(p.on[h.id], `data-act="shhost" data-arg="${h.id}" aria-label="${h.label}" data-k="shh-${h.id}"`, shCell(n, h).old)}${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>${will(h)}</small></span><span class="rs">${shCell(n, h).unk ? st('unknown') : ''}</span></div>`).join('')}</div></div>
        ${rest.length ? `<div><h3>Hosts that are not chosen, and hosts that connect later</h3><div class="blist">${rad('shl', p.later === 'get', 'data-act="shlater" data-arg="get" data-k="shl-get"', 'Share the value. Hosts not chosen keep theirs as exceptions.', 'A host that connects later gets the shared value.')}${rad('shl', p.later === 'keep', 'data-act="shlater" data-arg="keep" data-k="shl-keep"', 'Do not share. Save the value on each chosen host.', 'A host that connects later keeps the built-in default. A later change has to be made on each host.')}</div><p class="cap" style="margin-top:6px">Subyard has no value for a group of hosts: a value is for all connected hosts or for one.</p></div>` : `<p class="cap">Every connected host gets the value, and so does a host that connects later.</p>`}`,
        `${cancelBtn()}${btn('Review changes', 'data-act="shreview" data-k="sh-review" data-af', 'suggested')}`, 'Make the same');
    }
    if (o === 'shreview') {
      const save = sh.run; shBuild(); const r = sh.run; sh.run = save;
      const ids = [...new Set(r.steps.map(s => s.h))];
      const stop = r.mode === 'stop';
      const txt = s => { const t = shStepText(r, s); return `<li${s.st === 'later' ? ' class="dim"' : ''}>${t[0]}.${s.kind === 'apply' ? ` Value in force: ${val(shCell(n, findHost(s.h)).v)} becomes ${val(r.v || d.d)}.` : ''}${s.pull ? ` <span class="cap">${shPull(s).trim()}</span>` : ''}${s.st === 'later' ? ' <span class="cap">When the host answers.</span>' : ''}</li>`; };
      const stepN = r.steps.filter(s => s.st !== 'later').length, pull = r.steps.some(s => s.pull), anyApply = r.steps.some(s => s.kind === 'apply');
      const role = id => id === r.writer && r.steps.some(s => s.kind === 'write') ? ' · saves the shared value' : id === r.writer && r.steps.some(s => s.kind === 'unshare') ? ' · removes the shared value' : '';
      const untouched = ms.filter(h => !ids.includes(h.id));
      const warnPin = r.steps.some(s => s.kind === 'pin' && s.st === 'later');
      const applyN = r.steps.filter(s => s.kind === 'apply').reduce((a, s) => a + s.ys.length, 0);
      const none = h => { const c = shCell(n, h); return c.old ? `Skipped: Subyard ${h.engine} there does not know this setting.` : !p.on[h.id] ? `Not chosen. Keeps ${c.v}${c.src === 'own' ? ', saved on this host' : c.src === 'exc' ? ', as its exception' : ''}.` : r.mode === 'each' ? `Nothing to change: it has ${c.v} already, saved on this host.` : 'Nothing to change: it already follows the shared value.'; };
      return dlg(stop ? `Review: stop sharing ${q(d.desc)}` : `Review: ${q(d.desc)} becomes ${esc(p.v)}`, `${plural(ids.length, 'host')} · ${plural(stepN, 'step')} · nothing has changed yet`,
        `<dl class="pfacts"><div><dt>${stop ? 'Removed' : r.mode === 'each' ? 'Saved' : 'Shared value saved'} by</dt><dd>${r.mode === 'each' ? 'each host itself' : r.steps.some(s => s.kind === 'write' || s.kind === 'unshare') ? findHost(r.writer).label : 'already saved'}</dd></div><div><dt>Yards to apply in</dt><dd>${applyN || 'none'}</dd></div><div><dt>A host that connects later</dt><dd>${stop || r.mode === 'each' ? 'keeps the built-in default' : 'gets the shared value'}</dd></div></dl>
        ${warnPin ? `<div class="blist"><div class="brow wrapn">${st('attn', { bare: true })}<span class="rt"><b class="wrap2">A host that is not chosen cannot be reached</b><small>Its exception is written when it answers. If it receives the shared settings before that, it takes the shared value.</small></span></div></div>` : ''}
        ${ids.map(id => { const h = findHost(id); return `<div><h3>${ids.indexOf(id) + 1} · ${h.label}${role(id)}${p.on[id] === false && !stop ? ' · not chosen' : ''}</h3><div class="blist"><ul class="cons">${r.steps.filter(s => s.h === id).map(txt).join('')}${stop && r.keep && id !== r.writer ? `<li>Takes the removal with its next receive. Its value in force stays ${val(shCell(n, h).v)}.</li>` : ''}${!stop && d.applies === 'yard init' && p.on[id] && r.mode === 'share' && !r.steps.some(s => s.h === id && (s.kind === 'apply' || s.st === 'later')) ? `<li>Nothing to apply in its yards: the value in force stays ${val(shCell(n, h).v)}.</li>` : ''}</ul></div></div>`; }).join('')}
        ${untouched.length ? `<div><h3>No change</h3><div class="blist"><ul class="cons">${untouched.map(h => `<li><b>${h.label}.</b> ${none(h)}</li>`).join('')}</ul></div></div>` : ''}
        ${pull ? '<p class="cap">A host can save to the shared settings only when it has the newest ones. So a host that saves after another host receives them in the same step.</p>' : ''}
        ${anyApply ? '<p class="cap">Applying settings in a yard applies everything that waits in that yard, not only this setting. The plan of the host lists the rest.</p>' : ''}
        <p class="cap">Each host then shows its own plan before it changes anything, in this order. If one host fails, the others go on where they do not depend on it, and what is left stays visible in Shared settings.</p>`,
        `${btn('Back', 'data-act="shback" data-k="sh-rback"')}${btn('Start', 'data-act="shstart" data-k="sh-start" data-af', 'suggested')}`, 'Review changes');
    }
    if (o === 'shstop') {
      const sv = shShared(n);
      return dlg(`Stop sharing ${q(d.desc)}?`, `Shared value now: <b class="mono">${esc(sv === null ? 'none' : sv)}</b> · ${plural(ms.length, 'host')}`,
        `<div><h3>What each host has afterwards</h3><div class="blist">${rad('shs', p.stop === 'keep', 'data-act="shstopm" data-arg="keep" data-k="shs-keep"', `Each host keeps ${d.kind === 'file' ? 'its file' : esc(sv)} as its own value`, 'No value in force changes. A later change has to be made on each host.')}${rad('shs', p.stop === 'default', 'data-act="shstopm" data-arg="default" data-k="shs-def"', `Each host goes back to the built-in default${d.d ? ' (' + d.d + ')' : ''}`, 'The value in force changes on every host that follows the shared value now.')}</div></div>
        <div><h3>Hosts</h3><div class="blist">${ms.map(h => `<div class="brow compact wrapn">${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>${shLong(n, h)}</small></span><span class="rs"><span class="setval">${esc(shCell(n, h).v)}</span></span></div>`).join('')}</div></div>
        <p class="cap">A host that connects later gets the built-in default.</p>`,
        `${cancelBtn()}${btn('Review changes', 'data-act="shreview" data-arg="stop" data-k="sh-review" data-af', 'suggested')}`, 'Stop sharing');
    }
    if (o === 'shsetup') {
      const all = shAll();
      return dlg('Set up shared settings', 'Where the shared settings are kept and which hosts use them. Each host shows its own plan before it changes anything.',
        `<div><h3>1 · Where they are kept</h3><div class="blist"><div class="erow"><label for="sh-url">Address of an empty private Git repository</label><input id="sh-url" data-k="sh-url" data-af type="text" value="${SHD.repo}" spellcheck="false" autocomplete="off"></div></div><p class="cap" style="margin-top:6px">Create the empty repository at your Git service first. Each host signs in to it with its own key; Veranda stores no password for it.</p></div>
        <div><h3>2 · Hosts to connect</h3><div class="blist">${all.map((h, i) => `<div class="brow compact wrapn shpick">${ckb(p.on[h.id], `data-act="shhost" data-arg="${h.id}" aria-label="${h.label}" data-k="shh-${h.id}"`, h.status !== 'ok')}${ic(hicon(h))}<span class="rt"><b>${h.label}</b><small>${h.status !== 'ok' ? 'cannot be read now · connect it later' : shAll().filter(x => p.on[x.id])[0] === h ? 'connects first and starts the list' : 'connects after that'}</small></span></div>`).join('')}</div></div>
        <div><h3>3 · What is shared</h3><div class="blist"><div class="brow compact wrapn">${st('info', { bare: true })}<span class="rt"><small>Nothing yet. Connecting changes no value on a host: what a host has saved keeps winning. Afterwards the overview shows what is the same already and what differs, and you choose what to share.</small></span></div></div></div>`,
        `${cancelBtn()}${btn('Continue', 'data-act="shstart" data-arg="setup" data-k="sh-start" data-af', 'suggested')}`, 'Set up shared settings');
    }
    if (o === 'shjoin') {
      const h = findHost(sh.join), rows = SHD.rows.filter(x => shShared(x) !== null && shDef(x).kind !== 'file');
      const takes = rows.filter(x => shCell(x, h).src === 'default' && shCell(x, h).v !== shShared(x)), stays = rows.filter(x => shCell(x, h).src !== 'default' && shCell(x, h).src !== 'shared');
      return dlg(`Connect ${h.label} to the shared settings`, `Compared with what ${shMembers().length ? shMembers().map(x => x.label).join(' and ') : 'the other hosts'} follow`,
        `<div><h3>Changes on ${h.label} when it joins <span class="cap">${takes.length}</span></h3><div class="blist">${takes.length ? takes.map(x => `<div class="brow compact wrapn"><span class="rt"><b class="wrap2">${shDesc(x)}</b><small>It has no value of its own, so the shared one takes over. Applied in its yards as a separate step.</small></span><span class="rs"><span class="arrow sharrow"><span class="mono">${esc(shCell(x, h).v)}</span>${ic('arrow')}<b class="mono">${esc(shShared(x))}</b></span></span></div>`).join('') : '<div class="brow compact"><span class="rt"><small>None.</small></span></div>'}</div></div>
        <div><h3>Stays as it is on ${h.label} <span class="cap">${stays.length}</span></h3><div class="blist">${stays.length ? stays.map(x => `<div class="brow wrapn"><span class="rt"><b class="wrap2">${shDesc(x)}</b><small>Saved on ${h.label}: ${esc(shCell(x, h).v)}. Shared: ${esc(shShared(x))}. Its own value keeps winning until you decide.</small></span><span class="rs"><select aria-label="What ${h.label} does with ${shDesc(x)}" data-k="shk-${x}"><option>Decide later</option><option>Use the shared value</option><option>Keep as an exception</option></select></span></div>`).join('') : '<div class="brow compact"><span class="rt"><small>None.</small></span></div>'}</div></div>
        <p class="cap">The host makes the plan for connecting. Each choice above is its own step afterwards, shown in the overview until it is done.</p>`,
        `${cancelBtn()}${btn('Review plan', 'data-act="shjoinplan" data-k="sh-joinplan" data-af', 'suggested')}`, 'Connect a host');
    }
    return '';
  }
  /* Which scene the shared-settings page corresponds to: it picks the notes under the window. */
  function shScene() {
    const sh = S.sh || SH0(), t = sh.tag, o = S.overlay;
    if (o === 'shsetup') return 'sh-first-setup';
    if (o === 'shjoin') return 'sh-join';
    if (o === 'shstop') return 'sh-stop';
    if (o === 'shmake') return t === 'some' ? 'sh-some' : 'sh-make';
    if (o === 'shreview') return sh.pick && sh.pick.mode === 'stop' ? 'sh-stop-review' : t === 'some' ? 'sh-some-review' : t === 'offline' ? 'sh-offline-review' : 'sh-review';
    if (sh.view === 'run') { const r = sh.run; return r && r.steps.some(s => s.st === 'fail') ? 'sh-partial' : r && !shOpenRun(r) ? 'sh-done' : t === 'some' && r && r.steps.some(s => s.pull) ? 'sh-some-run' : 'sh-run'; }
    if (!shMembers().length) return 'sh-first';
    if (sh.view === 'setting') return t === 'override' ? 'sh-override' : t === 'changed' ? 'sh-changed' : 'sh-setting';
    if (S.tab === 'hosts') return t === 'many' ? 'sh-hosts' : 'sh-one';
    if (shOpenRun(sh.run)) return 'sh-continue';
    return { many: 'sh-many', offline: 'sh-offline', changed: 'sh-changed', one: 'sh-one' }[t] || 'sh-overview';
  }
  /* A scene can start in the middle of an operation. */
  function shAuto() {
    const sh = S.sh, a = sh.auto;
    if (SHOVL.includes(S.overlay) || a) { const p = sh.pick || {}; shPickInit(p.v); if (S.overlay === 'shsetup') { sh.pick.mode = 'setup'; shAll().forEach(h => { sh.pick.on[h.id] = h.status === 'ok'; }); } Object.assign(sh.pick, p, { on: Object.assign(sh.pick.on, p.on) }); }
    if (!a) return;
    sh.auto = '';
    shBuild(); sh.view = a === 'cont' ? 'list' : 'run'; const r = sh.run;
    const fin = s => { s.st = 'done'; shEffect(s); };
    if (a === 'done') r.steps.forEach(s => { if (s.st !== 'later') fin(s); });
    if (a === 'partial' || a === 'cont') r.steps.forEach(s => { if (s.h === r.writer) fin(s); else if (s.kind === 'recv') { s.st = 'fail'; s.why = 'gitauth'; } });
  }
  function shClick(a, arg, d) {
    const sh = S.sh; const re = keep => { S.id = sceneFor(); render(keep); };
    switch (a) {
      case 'shopen': if (!S.sh) S.sh = SH0(); S.sh.view = 'list'; return open({ page: 'shared', tab: 'settings' });
      case 'shset': if (!S.sh) S.sh = SH0(); S.sh.set = arg; S.sh.view = 'setting'; return open({ page: 'shared', tab: 'settings' });
      case 'shview': sh.view = arg; S.overlay = null; return re();
      case 'shfilter': sh.filter = arg; return render(true);
      case 'shexp': sh.exp = Object.assign({}, sh.exp, { [arg]: !sh.exp[arg] }); return render(true);
      case 'shmake': shPickInit(arg || ''); S.overlay = 'shmake'; return re();
      case 'shback': S.overlay = sh.pick.mode === 'stop' ? 'shstop' : 'shmake'; sh.pick.mode = 'share'; return re();
      case 'shstop': shPickInit(''); S.overlay = 'shstop'; return re();
      case 'shsetup': shPickInit(''); sh.pick.mode = 'setup'; shAll().forEach(h => { sh.pick.on[h.id] = h.status === 'ok'; }); S.overlay = 'shsetup'; return re();
      case 'shval': sh.pick.v = arg; return render(true);
      case 'shhost': sh.pick.on[arg] = !sh.pick.on[arg]; return render(true);
      case 'shlater': sh.pick.later = arg; return render(true);
      case 'shstopm': sh.pick.stop = arg; return render(true);
      case 'shreview': if (arg === 'stop') sh.pick.mode = 'stop'; if (sh.pick.mode !== 'stop' && !Object.values(sh.pick.on).some(Boolean)) return toast('Choose at least one host.'); S.overlay = 'shreview'; return re();
      case 'shstart': if (arg === 'setup') { sh.pick.mode = 'setup'; if (!Object.values(sh.pick.on).some(Boolean)) return toast('Choose at least one host.'); } shBuild(); sh.view = 'run'; S.overlay = null; return re();
      case 'shfix': { shPickInit(shShared(sh.set)); sh.pick.on = { [arg]: true }; shMembers().forEach(h => { if (h.id !== arg) sh.pick.on[h.id] = false; }); S.overlay = 'shreview'; return re(); }
      case 'shplan': S.plan = 'shstep'; S.overlay = 'plan'; S.after = null; return render();
      case 'shretry': { const s = sh.run.steps[+arg]; if (s && !shCur()) { s.st = 'now'; s.why = ''; } S.plan = 'shstep'; S.overlay = 'plan'; return re(); }
      case 'shfinish': sh.view = 'list'; if (sh.run && sh.run.mode === 'setup') sh.tag = 'pair'; if (!shOpenRun(sh.run)) sh.run = null; S.op = null; return re();
      case 'shjoin': sh.join = arg; S.overlay = 'shjoin'; return re();
      case 'shjoinplan': S.plan = 'shjoin'; S.overlay = 'plan'; S.after = null; return render();
      case 'shupdate': S.h = arg; S.plan = 'update'; S.overlay = 'plan'; S.after = null; return render();
    }
  }
  const SHOVL = ['shmake', 'shreview', 'shstop', 'shsetup', 'shjoin'];
  const SHACTS = ['shopen', 'shset', 'shview', 'shfilter', 'shexp', 'shmake', 'shback', 'shstop', 'shsetup', 'shval', 'shhost', 'shlater', 'shstopm', 'shreview', 'shstart', 'shfix', 'shplan', 'shretry', 'shfinish', 'shjoin', 'shjoinplan', 'shupdate'];
  const SHNOP = () => ({ title: 'Nothing to do', from: '', tags: ['read', 'reversible'], cons: [], steps: [['none', '-', '-', '-', '-', '-']], ok: 'Close' });
  function shJoinPlan() {
    const sh = S.sh; if (!sh || !sh.join) return SHNOP();
    const h = findHost(sh.join), at = placeOf(h);
    return { title: `Connect ${at} to the shared settings?`, from: h.label, host: h, tags: ['bounded-write', 'reversible', 'local-metadata', 'external-system'], ch: `saved settings of ${at}`,
      cons: [`Copies the repository ${SHD.repo} to ${at}.`, `Registers ${at} in it as “${h.hostId}”.`, 'Values saved on the host itself keep precedence. A shared value takes over only where the host has none of its own.'],
      steps: [['sync.connect', 'checkout', 'absent', 'clone at origin/main', 'empty destination, credential-free URL', 'registered path points at the validated checkout'], ['sync.cache', 'Git settings cache', 'absent', 'generation 1', 'candidate passes source validation', 'native rebuild proves the approved content and ownership are converged']],
      ok: 'Connect', work: `Connecting ${h.label}…`, done: `${h.label} is connected to the shared settings. Its own values stay in force where it has them.`,
      end: () => { sh.none = shNone().filter(x => x !== h.id); SHD.rows.forEach(n => { const c = shCell(n, h); if (c.src === 'default' && shShared(n) !== null) shPut(n, h.id, { src: 'shared', v: shShared(n), applied: c.v === shShared(n) ? c.applied : false }); }); if (sh.tag === 'join' || sh.tag === 'one') sh.tag = 'pair'; S.id = sceneFor(); } };
  }

  /* ---------- render ---------- */
  function winAttrs(el, st2) {
    el.className = 'gtk win' + (V.width === 'narrow' ? ' narrow' : '') + (V.marks ? '' : ' nomarks') + (V.adv ? ' adv' : '');
    el.dataset.theme = V.theme; el.dataset.accent = V.accent; el.dataset.pane = st2.page === 'setup' ? 'content' : st2.pane;
  }
  function render(keepFocus) {
    if (!root) return;
    const act = document.activeElement; const inside = root.contains(act);
    const key = inside && act.dataset ? act.dataset.k : null;
    const sel = inside && act.tagName === 'INPUT' && act.type === 'text' ? [act.selectionStart, act.selectionEnd] : null;
    const sc = root.querySelector('.content .scroll'); const top = keepFocus && sc ? sc.scrollTop : 0;
    const dsc = root.querySelector('.dialog .dbody'); const dtop = keepFocus && dsc ? dsc.scrollTop : 0;
    winAttrs(root, S);
    root.innerHTML = (S.page === 'setup' ? '' : side()) + content() + overlay() + popover() + (S.toast ? `<div class="toast" role="status">${esc(S.toast)}</div>` : '');
    const sc2 = root.querySelector('.content .scroll'); if (sc2 && top) sc2.scrollTop = top;
    const dsc2 = root.querySelector('.dialog .dbody'); if (dsc2 && dtop) dsc2.scrollTop = dtop;
    if (inside) {
      let t = null; const vis = q => [...root.querySelectorAll(q)].find(e => e.offsetParent !== null);
      if (S.overlay) t = (key && root.querySelector(`[data-ovl] [data-k="${CSS.escape(key)}"]:not([disabled])`)) || root.querySelector('[data-ovl] [data-af]') || root.querySelector('[data-ovl] .dfoot .btn:not([disabled])');
      else if (S.pop) t = (key && root.querySelector(`.pop [data-k="${CSS.escape(key)}"]`)) || root.querySelector('.pop .btn:not([disabled])');
      else t = (keepFocus && key && vis(`[data-k="${CSS.escape(key)}"]:not([disabled])`)) || (S.page === 'setup' && root.querySelector('.content [data-af]')) || root.querySelector('.content h1[tabindex]');
      if (t) { t.focus({ preventScroll: true }); if (sel && t.tagName === 'INPUT' && t.dataset.k === key) try { t.setSelectionRange(sel[0], sel[1]); } catch (e) { /* not a text field */ } }
    }
    clearInterval(timer); timer = null;
    const exp = root.querySelector('#exp');
    if (exp) { let left = 281; timer = setInterval(() => { left--; const e = root.querySelector('#exp'); if (!e) return clearInterval(timer); if (left <= 0) { clearInterval(timer); e.textContent = '0:00'; const f = root.querySelector('#planfoot'); if (f) f.innerHTML = `<span style="flex:1;align-self:center">This confirmation is no longer valid.</span>${btn('Review again', 'data-act="plan" data-arg="' + S.plan + '"', 'suggested')}`; return; } e.textContent = Math.floor(left / 60) + ':' + String(left % 60).padStart(2, '0'); }, 1000); }
    clearTimeout(toastTimer);
    if (S.toast) toastTimer = setTimeout(() => { S.toast = null; const t = root.querySelector('.toast'); if (t) t.remove(); }, 3600);
    syncChrome();
  }
  /* Which scenario the current page corresponds to: it picks the notes under the window. */
  function sceneFor() {
    if (S.page === 'shared') return shScene();
    if (S.page === 'setup') return S.overlay === 'sudo' ? (S.srvpw ? 'fr-server-password' : 'fr-password') : FR_SCENE[S.fr] || 'first-run';
    if (S.page === 'hosts') return S.fleet === 'large' ? 'large' : 'hosts';
    if (S.page === 'connect') return S.step === 1 ? (S.nokey ? 'connect-nokey' : 'connect') : S.step === 2 ? 'connect-key' : S.cvar === 'old' ? 'connect-old' : S.cvar === 'nosub' ? 'connect-nosubyard' : 'connect-done';
    if (S.page === 'errkey') return 'err-key';
    if (S.page === 'errmissing') return 'err-missing';
    if (S.page === 'host') { const h = findHost(S.h); if (h.status === 'none') return 'no-subyard'; if (h.status === 'offline') return 'err-unreachable'; return { settings: 'host-settings', repo: S.repo ? 'repo-diverged' : 'repo', trust: 'trust', network: 'network' }[S.tab] || 'host'; }
    if (S.ov[S.y] === 'invalid' && S.tab === 'overview') return 'yard-invalid';
    if (S.fleet === 'fresh') return 'journey';
    if (S.tab === 'apps') return SC[S.id] && SC[S.id].tab === 'apps' && SC[S.id].page === 'yard' ? S.id : S.fleet === 'laptop' ? 'apps-remote' : 'apps';
    return { settings: 'settings', envs: 'envs' }[S.tab] || 'yard';
  }
  /* What a scene opened from the page's buttons would do by itself next. Held until flush(). */
  function kick() {
    if (S.page === 'setup') return frKick();
    const w = SC[S.id] && SC[S.id].work;
    if (w) { const f = findYard(S.y); const a = appById(w); S.op = 'run'; S.opTitle = `Setting up ${a.name} in ${f.y.name} on ${f.h.label}…`; S.opPlan = 'appon'; S.appId = w; later(() => { setApp(f.key, w, 'ready'); S.op = 'done'; S.opTitle = ''; S.opDone = `${a.name} is ready in yard ${f.y.name}`; render(true); }); }
  }
  function go(id, extra, keep) {
    dropPending();
    const d = SC[id] || SC.hosts;
    S = Object.assign(BASE(), keep || {}, d, extra || {}, { id: SC[id] ? id : 'hosts' });
    S.ov = Object.assign({}, S.ov); if (S.inst) S.inst = Object.assign({}, S.inst);
    if (S.sh) { S.sh = Object.assign(SH0(), JSON.parse(JSON.stringify(S.sh))); shAuto(); }
    holding = true; kick(); holding = false;
    render();
  }
  const nav = (id, extra) => go(id, extra, { fleet: S.fleet, collapsed: S.collapsed, toast: null, app: S.app, tools: S.tools, kauth: S.kauth, added: S.added, ghOn: S.ghOn, sh: S.sh });
  /* Move between hosts, yards and their sections. A running operation and its bar stay. */
  function open(patch) {
    Object.assign(S, { overlay: null, pop: null, toast: null, pane: 'content', sq: '', sf: 'changed', draft: null, repair: false, sub: false }, patch);
    S.id = sceneFor(); render();
  }
  function goHost(id, tab) { const h = findHost(id); if (h.status === 'key') return nav('err-key', { h: id }); open({ page: 'host', h: id, tab: h.status === 'ok' ? (tab || 'overview') : 'overview' }); }
  function toast(t) { S.toast = t; S.pop = null; render(true); }

  /* ---------- operations ---------- */
  function runOp(title, endFn, done, plan) {
    S.op = 'run'; S.opTitle = title; S.opPlan = plan || ''; S.cancel = false; render(true);
    later(() => { S.op = 'done'; S.opDone = done; S.opTitle = ''; if (endFn) endFn(); render(true); }, 1700);
  }
  function runPlan(p) {
    S.overlay = null; S.pwErr = '';
    if (p.setup) return frGo('creating');
    if (p.secret) { S.overlay = 'secret'; S.secErr = false; return render(); }
    if (p.run) { S.op = 'run'; S.opVerb = 'Stop'; S.opTitle = ''; S.opPlan = ''; S.cancel = false; S.opY = S.opY || S.y; S.ov[S.opY] = 'stopping'; S.id = 'op-run'; return render(); }
    const after = S.after, plan = S.plan; S.after = null;
    const fin = () => { if (p.end) p.end(); if (plan === 'profsel') S.draft = null; if (plan === 'regadd') S.regAdded = true; if ((plan === 'set' || plan === 'unset') && S.ov[S.y] === 'invalid') delete S.ov[S.y]; };
    if (p.work) { if (p.begin) p.begin(); return runOp(p.work, () => { fin(); if (plan === 'allowkey' && after === 'connect') connectApp(S.appId); }, p.done, plan); }
    fin(); S.op = 'done'; S.opDone = p.done; render();
  }
  /* "Connect": one button, one action per kind of app. */
  function connectApp(id) {
    const f = findYard(S.y); const a = appById(id); S.appId = id; S.pop = null;
    if (id === 'orca') { S.orca = ''; S.overlay = 'orcapair'; return render(); }
    if (!keyAllowed(f)) { S.after = 'connect'; S.plan = 'allowkey'; S.overlay = 'plan'; return render(); }
    S.after = null; S.appMsg = `Connecting ${a.name} on this computer…`; setApp(f.key, id, 'working');
    runOp(`Adding yard ${f.y.name} to ${a.name} on this computer…`, () => { S.appMsg = ''; setApp(f.key, id, 'connected'); }, `${a.name} on this computer lists yard ${f.y.name} as “${machineName(f)}”`);
  }

  function onClick(e) {
    const t = e.target.closest('[data-nav],[data-yard],[data-host],[data-tab],[data-act]');
    if (S.pop && !e.target.closest('.pop') && !(t && t.dataset.act === 'pop')) { S.pop = null; S.sub = false; if (!t) return render(true); }
    if (e.target.matches('[data-ovl]')) { return closeOverlay(); }
    if (!t || t.disabled) return;
    const d = t.dataset;
    if (d.nav) { const ex = {}; if (d.repair) ex.repair = true; return nav(d.nav, ex); }
    if (d.yard) return open({ page: 'yard', y: d.yard, tab: d.tab || 'overview' });
    if (d.host) return goHost(d.host, d.tab);
    if (d.tab) return open({ tab: d.tab });
    const a = d.act, arg = d.arg; const f = findYard(S.y);
    if (SHACTS.includes(a)) return shClick(a, arg, d);
    switch (a) {
      case 'back': S.pane = 'side'; return render();
      case 'palette': S.overlay = 'palette'; S.q = ''; S.pi = 0; S.pop = null; return render();
      case 'pop': {
        const r = t.getBoundingClientRect(), w = root.getBoundingClientRect();
        S.popAt = { top: Math.round(r.bottom - w.top + 4), left: Math.round(r.left - w.left), right: Math.round(w.right - r.right), wide: w.width };
        { const same = S.pop === arg && (!d.rg || d.rg === S.rg) && (!d.app || d.app === S.appId); if (d.rg) S.rg = d.rg; if (d.app) S.appId = d.app; S.pop = same ? null : arg; S.sub = false; } return render(true);
      }
      case 'collapse': S.collapsed[arg] = !S.collapsed[arg]; return render(true);
      case 'disc': S.open = Object.assign({}, S.open, { [arg]: !isOpen(arg, d.def === '1') }); return render(true);
      case 'adv': V.adv = !V.adv; S.pop = null; return render(true);
      case 'sub': S.sub = !S.sub; return render(true);
      case 'toast': return toast(arg);
      case 'toastclose': S.overlay = null; return toast(arg);
      case 'report': return toast('Report saved to Documents/veranda-report.txt');
      case 'shell': { const [k, p] = arg.split('|'); return toast(`A terminal opens in ${p}${V.adv ? `: yard -Y ${k} shell ${p}` : ''}`); }
      case 'code': { const [k, p] = arg.split('|'); return toast(`VS Code opens ${p} in yard ${k.split('/')[1]}`); }
      case 'stop': S.opY = arg; S.plan = 'stop'; S.overlay = 'plan'; S.pop = null; return render();
      case 'start': { const ff = findYard(arg); S.overlay = null; S.opY = arg; S.opVerb = 'Start'; S.opTitle = ''; S.opPlan = ''; S.op = 'run'; S.cancel = false; S.ov[arg] = 'starting'; S.pop = null; render(true);
        return later(() => { S.ov[arg] = 'running'; S.op = 'done'; S.opDone = `${ff.y.name} on ${ff.h.label} is running`; render(true); }, 1700); }
      case 'plan': S.plan = arg; S.overlay = 'plan'; S.pop = null; S.after = null; if (d.tool) S.toolId = d.tool; if (d.sec) { S.sec = { name: d.sec, kind: /key/.test(d.sec) ? 'file' : 'value' }; S.gh = {}; } { const v = root.querySelector('#sv'); if (v) S.newval = v.value; } return render();
      case 'overlay': S.overlay = arg; S.pop = null; if (arg === 'github') S.gh = {}; return render();
      case 'closeovl': return closeOverlay();
      case 'discard': S.overlay = null; S.after = null; return toast('Nothing was changed.');
      case 'execute': { const p = planDef(); if (needsPassword(p)) { S.overlay = 'sudo'; S.pwErr = ''; S.id = sceneFor(); return render(); } return runPlan(p); }
      case 'pwshow': { const i = root.querySelector('#' + arg); if (i) { const show = i.type === 'password'; i.type = show ? 'text' : 'password'; t.setAttribute('aria-pressed', show); t.querySelector('span').textContent = show ? 'Hide' : 'Show'; i.focus(); } return; }
      case 'pwok': { const i = root.querySelector('#pw'); const v = i ? i.value : ''; S.pwErr = !v ? 'empty' : v === 'wrong' ? 'bad' : ''; if (S.pwErr) { render(true); const n = root.querySelector('#pw'); if (n) n.focus(); return; } return runPlan(planDef()); }
      case 'pwcancel': S.overlay = null; S.pwErr = ''; S.after = null; S.id = sceneFor(); return toast('Cancelled. Nothing was changed.');
      case 'opcancel': S.cancel = true; return render(true);
      case 'opdismiss': S.op = null; return render(true);
      case 'unkrefresh': S.overlay = null; S.ov[S.opY || WEB] = 'stopped'; S.op = 'done'; S.opDone = 'State refreshed: web is stopped. The unknown record is cleared.'; return render();
      case 'hf': S.hf = arg; return render(true);
      case 'sf': S.sf = arg; return render(true);
      case 'setting': S.set = arg; S.overlay = 'setting'; return render();
      case 'ptoggle': { const base = VD.profiles.filter(p => p.sel).map(p => p.n); const dft = (S.draft || base).slice(); const i = dft.indexOf(arg); if (i >= 0) dft.splice(i, 1); else dft.push(arg); S.draft = dft; return render(true); }
      case 'pdiscard': S.draft = null; return render(true);
      case 'swtoggle': t.setAttribute('aria-checked', t.getAttribute('aria-checked') !== 'true'); return;
      case 'vtheme': V.theme = arg; S.pop = null; return render(true);
      case 'cnext': { const v = root.querySelector('#c-dest'); S.dest = v ? v.value.trim() : S.dest; if (!S.dest) return toast('Type the address of the server.'); if (/198\.51\.100\.7|unreachable/.test(S.dest) && !S.cerr) { S.cerr = true; return render(true); } if (S.cerr && /198\.51\.100\.7|unreachable/.test(S.dest)) return toast('Still no answer from ' + S.dest); return nav('connect-key', { dest: S.dest }); }
      case 'repairdone': nav('hosts'); return toast('Veranda remembers the new key of forge.example. It reconnects at the next refresh.');
      case 'pick': return pick(+arg);

      /* first run */
      case 'setup': dropPending(); return open({ page: 'setup', fr: arg || 'where', frPath: 'local', keymade: false, srvpw: false });
      case 'fr': if (d.path) { S.frPath = d.path; if (d.path === 'local') S.srvpw = false; } return frGo(arg);
      case 'keygen': S.keymade = true; return render(true);
      case 'frapp': S.frApps = Object.assign({}, S.frApps, { [arg]: !S.frApps[arg] }); return render(true);
      case 'frtool': S.frTools = Object.assign({}, S.frTools, { [arg]: !S.frTools[arg] }); return render(true);
      case 'frfinish': {
        const srv = frSrv(); const key = srv ? 'cedar/default' : 'local/default'; const herdr = S.frApps.herdr ? 'connected' : 'off';
        dropPending();
        S = Object.assign(BASE(), { fleet: srv ? 'firstsrv' : 'first', page: 'yard', y: key, h: srv ? 'cedar' : 'local', tab: arg === 'project' ? 'overview' : 'apps', overlay: arg === 'project' ? 'addproject' : null,
          app: { [key]: { herdr, orca: 'off' } }, tools: { [key]: Object.assign({}, S.frTools) }, kauth: { [key]: true } });
        S.id = sceneFor(); if (arg === 'herdr') S.toast = `Herdr opens. Yard default is listed there as “${srv ? 'cedar' : 'juniper'}-default”.`;
        return render();
      }

      /* apps */
      case 'recheck': { S.checked = true; VD.apps.forEach(x => { if (S.got && S.got[x.id] && ['missing', 'elsewhere'].includes(appRaw(f.key, x.id))) setApp(f.key, x.id, x.id === 'code' ? 'ok' : 'ready'); }); return toast('Checked again just now'); }
      case 'getapp': S.got = Object.assign({}, S.got, { [arg]: true }); return toast(`The download page of ${appById(arg).name} opens in your browser.${S.page === 'yard' ? ' Then press “Check again”.' : ''}`);
      case 'openapp': return toast(arg === 'herdr' ? `Herdr opens. Yard ${f.y.name} is listed there as “${machineName(f)}”.` : `${appById(arg).name} opens.`);
      case 'appplan': { const [id, kind] = arg.split('|'); S.appId = id; S.plan = { on: 'appon', off: 'appoff', repair: 'apprepair', startsvc: 'appstartsvc', remove: 'appremove' }[kind]; S.overlay = 'plan'; S.pop = null; S.after = null; return render(); }
      case 'appconnect': return connectApp(arg);
      case 'allowkey': S.appId = arg; S.after = null; S.plan = 'allowkey'; S.overlay = 'plan'; return render();
      case 'appsync': return runOp(`Refreshing the projects of ${f.y.name} in Herdr…`, () => setApp(f.key, arg, 'connected'), `Herdr shows all projects of yard ${f.y.name}`);
      case 'oldreplace': S.overlay = null; S.appMsg = 'Replacing the old entry in Herdr…'; setApp(f.key, 'herdr', 'working'); return runOp(`Replacing the entry of ${f.y.name} in Herdr…`, () => { S.appMsg = ''; setApp(f.key, 'herdr', 'connected'); }, `Herdr lists the current yard ${f.y.name}`);
      case 'installext': return runOp('Installing the Remote - SSH extension in VS Code…', () => setApp(f.key, 'code', 'ok'), 'VS Code has its Remote - SSH extension');
      case 'appdisc': setApp(f.key, S.appId, 'ready'); return toast(`${appById(S.appId).name} on this computer no longer lists this yard.`);
      case 'orcalink': S.orca = 'link'; return render();
      case 'orcadone': setApp(f.key, 'orca', 'connected'); S.overlay = null; S.orca = ''; return toast(`Orca is paired with yard ${f.y.name}`);

      /* projects, installation, secrets */
      case 'apmode': S.ap = arg; return render(true);
      case 'apreview': { const u = root.querySelector('#ap-url'), n = root.querySelector('#ap-name'); const url = S.ap === 'git' ? ((u && u.value.trim()) || 'git@git.example:tidewatch/tide-charts.git') : '~/Projects/tide-charts';
        const name = (n && n.value.trim()) || url.replace(/\/+$/, '').replace(/\.git$/, '').split(/[/:]/).pop() || 'project';
        S.apv = { mode: S.ap, name: esc(name), url: esc(url) }; S.plan = 'addproject'; S.overlay = 'plan'; S.after = null; return render(); }
      case 'togh': open({ page: 'host', h: f.h.id, tab: 'trust' }); S.gh = {}; S.overlay = 'github'; return render();
      case 'install': S.inst = { mode: arg, phase: 'ask' }; S.overlay = 'install'; return render();
      case 'instrun': S.inst = Object.assign({}, S.inst, { phase: 'run' }); render(); return later(() => { if (S.overlay !== 'install') return; S.inst = Object.assign({}, S.inst, { phase: 'done' }); render(); }, 1800);
      case 'instdone': S.overlay = null; S.inst = null; S.cvar = ''; S.fleet = 'plus'; S.id = sceneFor(); return render();
      case 'ghfile': S.gh = { file: '~/Downloads/tidewatch-dev.2026-12-20.private-key.pem' }; S.secErr = false; return render(true);
      case 'ghreview': if (!S.gh.file) return toast('Choose the key file of the App first.'); S.sec = { name: 'GitHub App key', kind: 'file' }; S.plan = 'gh'; S.overlay = 'plan'; S.after = null; return render();
      case 'saview': { const n = root.querySelector('#sa-name'), k = root.querySelector('#sa-kind'); S.sec = { name: esc((n && n.value.trim()) || 'npm-token'), kind: k ? k.value : 'value' }; S.gh = {}; S.plan = 'secretadd'; S.overlay = 'plan'; S.after = null; return render(); }
      case 'secsave': { const s = S.sec || {}; const v = root.querySelector('#sec-v'); if (s.kind === 'file' ? !S.gh.file : !(v && v.value)) { S.secErr = true; return render(true); }
        S.secErr = false; S.overlay = null; const p = ['secretadd', 'secretrot', 'gh'].includes(S.plan) ? planDef() : null; if (p && p.end) p.end(); S.op = 'done'; S.opDone = p ? p.done : `${s.name || 'The secret'} is stored`; return render(); }
    }
  }
  function closeOverlay() {
    const was = S.overlay; S.overlay = null; S.pwErr = ''; S.secErr = false; S.orca = '';
    S.after = null;
    if (was === 'plan' && S.id === 'op-plan') S.id = 'yard';
    if (was === 'sudo' || S.page === 'shared') S.id = sceneFor();
    render(true);
    const h = root.querySelector('.content h1[tabindex]'); if (h && root.contains(document.activeElement) === false) h.focus({ preventScroll: true });
  }
  function onInput(e) {
    const t = e.target;
    if (t.id === 'pal-in') { S.q = t.value; S.pi = 0; return render(true); }
    if (t.id === 'set-q') { S.sq = t.value; return render(true); }
    if (t.id === 's-filter') { const q = t.value.trim().toLowerCase(); root.querySelectorAll('.srow.yard').forEach(r => { r.hidden = !!q && !r.textContent.toLowerCase().includes(q); }); }
    if (t.id === 'ap-url') { const p = root.querySelector('#ap-priv'); if (p) p.hidden = /^https?:/.test(t.value.trim()); }
  }
  function onKey(e) {
    const inWin = root.contains(document.activeElement);
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k' && S.page !== 'setup' && (inWin || document.activeElement === document.body || document.getElementById('proto').contains(document.activeElement))) {
      e.preventDefault(); S.overlay = 'palette'; S.q = ''; S.pi = 0; S.pop = null; render();
      const i = root.querySelector('#pal-in'); if (i) i.focus({ preventScroll: true }); return;
    }
    if (!inWin) return;
    if (e.key === 'Escape') { if (S.pop) { S.pop = null; S.sub = false; return render(true); } if (S.overlay) { e.preventDefault(); return closeOverlay(); } return; }
    if (e.altKey && /^[1-5]$/.test(e.key) && !S.overlay) {
      const tabs = S.page === 'host' && findHost(S.h).status === 'ok' ? hostTabs(findHost(S.h)) : S.page === 'yard' ? YARD_TABS : null; const t = tabs && tabs[+e.key - 1];
      if (t) { e.preventDefault(); return open({ tab: t[0] }); }
    }
    if (S.overlay === 'palette') {
      const n = paletteItems().length;
      if (e.key === 'ArrowDown') { e.preventDefault(); S.pi = (S.pi + 1) % Math.max(n, 1); return render(true); }
      if (e.key === 'ArrowUp') { e.preventDefault(); S.pi = (S.pi - 1 + n) % Math.max(n, 1); return render(true); }
      if (e.key === 'Enter') { e.preventDefault(); return pick(S.pi); }
    }
    /* Enter in a field of a form does what its main button does. */
    if (e.key === 'Enter' && e.target.tagName === 'INPUT' && e.target.type !== 'radio' && S.overlay !== 'palette') {
      const b = S.overlay ? root.querySelector('[data-ovl] .dfoot .btn.suggested:not([disabled])') : S.page === 'setup' ? root.querySelector('.sfootb .btn.suggested:not([disabled])') : null;
      if (b) { e.preventDefault(); return b.click(); }
    }
    if (e.key === 'Tab' && S.overlay) {
      const box = root.querySelector('[data-ovl]'); const f = [...box.querySelectorAll('button:not([disabled]):not([tabindex="-1"]),input:not([disabled]),select')];
      if (!f.length) return; const first = f[0], last = f[f.length - 1];
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); } else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
    }
  }

  /* ---------- page chrome around the prototype ---------- */
  function syncChrome() {
    document.querySelectorAll('[data-scene]').forEach(b => b.setAttribute('aria-current', b.dataset.scene === S.id));
    document.querySelectorAll('[data-view]').forEach(b => { const [k, v] = b.dataset.view.split(':'); b.setAttribute('aria-pressed', k === 'marks' ? V.marks : k === 'adv' ? V.adv : String(V[k]) === v); });
    const n = VD.notes[S.id] || VD.notes.hosts; const box = document.getElementById('notes');
    const sig = S.id + (pend.length ? '|held' : '');
    if (box && box.dataset.id !== sig) {
      box.dataset.id = sig;
      const demo = S.id === 'op-run' ? `<div class="demo"><span class="small">Show the outcome:</span><button type="button" class="pbtn" data-demo="done">success</button><button type="button" class="pbtn" data-scene-go="op-fail">failure</button><button type="button" class="pbtn" data-scene-go="op-unknown">unknown</button></div>`
        : pend.length ? `<div class="demo"><span class="small">In the product this step passes by itself:</span><button type="button" class="pbtn" data-demo="next">continue</button></div>` : '';
      box.innerHTML = `<h4>${n[0]}</h4><ul>${n[1].map(x => `<li>${x}</li>`).join('')}</ul>${demo}`;
    }
    const h = `#s=${S.id}&t=${V.theme}&w=${V.width}&a=${V.accent}&m=${V.marks ? 1 : 0}&x=${V.adv ? 1 : 0}`;
    clearTimeout(syncChrome.t);
    syncChrome.t = setTimeout(() => { if (location.hash !== h && syncChrome.ready) try { history.replaceState(null, '', h); } catch (e) { /* file:// may refuse */ } }, 200);
  }
  function buildChrome() {
    const sc = document.getElementById('scenes');
    sc.innerHTML = GROUPS.map((g, i) => `<div class="scene-group"><span>${g}</span><div>${Object.keys(SC).filter(k => SC[k].g === i).map(k => `<button type="button" class="pbtn" data-scene="${k}">${SC[k].t}</button>`).join('')}</div></div>`).join('');
    document.addEventListener('click', e => {
      const b = e.target.closest('[data-scene],[data-view],[data-scene-go],[data-demo]'); if (!b) return;
      if (b.dataset.scene) go(b.dataset.scene);
      else if (b.dataset.sceneGo) { go(b.dataset.sceneGo); const p = document.getElementById('proto'); if (p && !b.closest('#proto')) p.scrollIntoView(); }
      else if (b.dataset.demo === 'next') { flush(); syncChrome(); }
      else if (b.dataset.demo) { S.op = 'done'; S.ov[WEB] = 'stopped'; S.opDone = 'web on atlas.example is stopped'; render(); }
      else { const [k, v] = b.dataset.view.split(':'); V[k] = k === 'marks' ? !V.marks : k === 'adv' ? !V.adv : v; render(true); }
    });
  }
  function readHash() {
    const m = location.hash.match(/^#s=([\w-]+)(?:&t=(\w+))?(?:&w=(\w+))?(?:&a=(\w+))?(?:&m=(\d))?(?:&x=(\d))?/); if (!m) return false;
    if (m[2]) V.theme = m[2]; if (m[3]) V.width = m[3]; if (m[4]) V.accent = m[4]; if (m[5]) V.marks = m[5] === '1'; if (m[6]) V.adv = m[6] === '1';
    go(m[1]); return true;
  }

  document.addEventListener('DOMContentLoaded', () => {
    root = document.getElementById('win'); if (!root) return;
    buildChrome();
    root.addEventListener('click', onClick); root.addEventListener('input', onInput); document.addEventListener('keydown', onKey);
    if (!readHash()) go('hosts'); else { const p = document.getElementById('proto'); if (p && !/[?&]noscroll/.test(location.search)) p.scrollIntoView(); }
    syncChrome.ready = true;
  });
  window.VerandaProto = { go, flush: function () { flush(); syncChrome(); }, scenes: Object.keys(SC), view: function (o) { Object.assign(V, o); render(true); } };
})();
