/* Fictional hosts and yards, and the notes for each scene. No real hosts, people or paths. */
window.VD = (function () {
  'use strict';
  const p = (name, mode, target) => ({ name, mode: mode || 'clone', target: target || '' });
  const y = (name, state, kind, port, projects, extra) => Object.assign({ name, state, kind, port, projects: projects || [] }, extra || {});

  const local = {
    id: 'local', label: 'This computer', hostId: 'juniper', dest: '', engine: '0.43.1', rev: 7, status: 'ok',
    yards: [
      y('default', 'running', 'container', 2222, [p('fieldnotes-android', 'sync'), p('tidewatch-web', 'sync'), p('dotfiles')]),
      y('android', 'stopped', 'vm', 2223, [p('fieldnotes-android', 'clone', 'android'), p('emulator-recipes', 'sync')])
    ]
  };
  const atlas = {
    id: 'atlas', label: 'atlas.example', hostId: 'atlas', dest: 'dev@atlas.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Lc8v…dQ1',
    yards: [
      y('default', 'running', 'container', 2222, [p('infra-playbooks'), p('ledger-importer', 'sync'), p('scratchpad', 'sync')]),
      y('web', 'running', 'container', 2231, [p('tidewatch-api'), p('tidewatch-web'), p('mapkit-tiles', 'sync'), p('docs-site', 'sync'), p('billing-service', 'clone', 'default')], { findings: 2, sec: true }),
      y('android', 'running', 'vm', 2232, [p('fieldnotes-android', 'clone', 'android')]),
      y('docs', 'wait', 'container', 2233, [p('docs-site')])
    ]
  };
  const forge = { id: 'forge', label: 'forge.example', hostId: 'forge', dest: 'ops@forge.example:2222', engine: '', rev: 0, status: 'key', fp: 'u7Qm…xE7', yards: [] };
  const quarry = {
    id: 'quarry', label: 'quarry.example', hostId: 'quarry', dest: 'dev@quarry.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Hq3n…yK2',
    yards: [
      y('default', 'running', 'container', 2222, [p('ledger-importer'), p('report-builder')]),
      y('web', 'running', 'container', 2240, [p('tidewatch-api'), p('billing-service'), p('auth-gateway')]),
      y('android', 'running', 'vm', 2241, [p('fieldnotes-android', 'clone', 'android')]),
      y('api', 'running', 'container', 2242, [p('tide-ingest'), p('station-catalog')], { findings: 1 }),
      y('data', 'stopped', 'container', 2243, [p('scratchpad', 'sync')]),
      y('sandbox', 'stopped', 'container', 2244, [])
    ]
  };
  const harbor = {
    id: 'harbor', label: 'harbor.example', hostId: 'harbor', dest: 'dev@harbor.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Rm2x…p9A',
    yards: [
      y('default', 'running', 'container', 2222, [p('infra-playbooks')]),
      y('web', 'running', 'container', 2250, [p('billing-service'), p('invoice-renderer')]),
      y('mobile', 'running', 'vm', 2251, [p('fieldnotes-android', 'clone', 'android')]),
      y('docs', 'stopped', 'container', 2252, [p('docs-site', 'sync')]),
      y('tools', 'running', 'container', 2253, [p('mapkit-tiles'), p('place-index')])
    ]
  };
  const lab = {
    id: 'lab', label: 'lab-03.example', hostId: 'lab-03', dest: 'dev@lab-03.example', engine: '0.43.1', rev: 7, status: 'offline', seen: 'today 11:20', fp: 'Wd5k…t3C',
    yards: [
      y('default', 'running', 'container', 2222, [p('fuzz-corpus', 'sync')]),
      y('web', 'running', 'container', 2260, [p('tile-renderer-bench')]),
      y('android', 'stopped', 'vm', 2261, [p('parser-fuzz')])
    ]
  };
  /* A server set up by the first-run assistant: one yard, nothing else yet. */
  const cedar = { id: 'cedar', label: 'cedar.example', hostId: 'cedar', dest: 'dev@cedar.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Jt6r…w4N', fresh: true, yards: [y('default', 'running', 'container', 2222, [])] };
  /* Four small servers, used only by the ten-host scenes of "Shared settings". */
  const birch = { id: 'birch', label: 'birch.example', hostId: 'birch', dest: 'dev@birch.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Pb4s…m1X', yards: [y('default', 'running', 'container', 2222, [p('tide-ingest')])] };
  const ember = { id: 'ember', label: 'ember.example', hostId: 'ember', dest: 'dev@ember.example', engine: '0.43.0', rev: 7, status: 'ok', fp: 'Ze9c…k4V', yards: [y('default', 'running', 'container', 2222, [p('station-catalog')]), y('web', 'running', 'container', 2270, [p('docs-site')])] };
  const fjord = { id: 'fjord', label: 'fjord.example', hostId: 'fjord', dest: 'dev@fjord.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Tn3g…b8H', yards: [y('default', 'running', 'container', 2222, [p('report-builder')])] };
  const glade = { id: 'glade', label: 'glade.example', hostId: 'glade', dest: 'dev@glade.example', engine: '0.43.1', rev: 7, status: 'ok', fp: 'Vy7d…q2S', yards: [y('default', 'running', 'container', 2222, [p('place-index')]), y('tools', 'running', 'container', 2280, [p('mapkit-tiles')])] };
  const clone = (h, patch) => Object.assign({}, h, patch);
  const noSubyardHere = clone(local, { status: 'none', yards: [], engine: '' });

  const fleets = {
    normal: [local, atlas, forge],
    large: [local, atlas, quarry, harbor, lab, forge],
    plus: [local, atlas, quarry, forge],
    empty: [noSubyardHere],
    atlasdown: [local, clone(atlas, { status: 'offline', seen: 'today 14:02' }), forge],
    /* one computer, freshly installed: the "Herdr shows nothing" journey */
    fresh: [clone(local, { fresh: true, yards: [y('default', 'running', 'container', 2222, [p('fieldnotes-android', 'sync'), p('tidewatch-web', 'sync'), p('dotfiles')])] })],
    /* where the first-run assistant ends */
    first: [clone(local, { fresh: true, yards: [y('default', 'running', 'container', 2222, [])] })],
    firstsrv: [noSubyardHere, cedar],
    /* a laptop with the apps and no Subyard of its own */
    laptop: [noSubyardHere, atlas, forge],
    /* "Shared settings": a laptop and a server, then three, four with one offline, and ten */
    pair: [local, atlas],
    trio: [local, atlas, quarry],
    quad: [local, atlas, quarry, lab],
    ten: [local, atlas, quarry, harbor, lab, birch, ember, fjord, glade, forge]
  };

  /* desc and grp are what the product shows; n is the engine's name, shown second and in advanced details. */
  const settings = [
    { n: 'SSH_PORT', desc: 'Port for connecting to the yard', grp: 'Network', v: '2231', d: '2222', type: 'port', range: '1–65535', owner: 'host-network', src: 'yard', store: 'local', applies: 'next command', scopes: ['yard', 'host'], syncable: true,
      layers: [['Yard web', 'local', '2231', 'effective'], ['Host atlas', 'Git', '2230', 'overridden'], ['Shipped default', '', '2222', 'overridden']] },
    { n: 'WEB_PREVIEW_HOST_PORT', desc: 'Port for web previews', grp: 'Network', v: '32231', d: '32231', type: 'port', range: '1024–65535', owner: 'host-network', src: 'default', store: '', applies: 'yard init', scopes: ['yard', 'host'], syncable: true },
    { n: 'YARD_KIND', desc: 'Yard type', grp: 'Yard', v: 'container', d: 'container', type: 'name', en: ['container', 'vm'], owner: 'yard-runtime', src: 'default', store: '', applies: 'yard init', scopes: ['yard'], syncable: true },
    { n: 'YARD_IMAGE', desc: 'System image', grp: 'Yard', v: 'images:debian/13', d: 'images:debian/13', type: 'image-reference', owner: 'yard-runtime', src: 'host', store: 'Git', applies: 'yard init', scopes: ['yard', 'host', 'shared'], syncable: true },
    { n: 'LIMITS_CPU', desc: 'Processor cores', grp: 'Yard', v: '6', d: '', type: 'integer', range: '1–256', owner: 'yard-runtime', src: 'yard', store: 'local', applies: 'yard init', scopes: ['yard', 'host'], syncable: true },
    { n: 'LIMITS_MEMORY', desc: 'Memory limit', grp: 'Yard', v: '12GiB', d: '', type: 'size', owner: 'yard-runtime', src: 'yard', store: 'Git', applies: 'yard init', scopes: ['yard', 'host'], syncable: true },
    { n: 'DEV_USER', desc: 'Name of the developer user', grp: 'Yard', v: 'dev', d: 'dev', type: 'name', owner: 'yard-runtime', src: 'default', store: '', applies: 'yard init', scopes: ['host', 'shared'], syncable: true },
    { n: 'ENVIRONMENT_PROFILES', desc: 'Environments and apps turned on', grp: 'Environments and tools', v: 'default android herdr', d: 'default', type: 'name-list', owner: 'profiles', src: 'yard', store: 'local', applies: 'yard init', scopes: ['yard', 'host', 'shared'], syncable: true, tab: 'envs', where: 'Changed in Apps and Environments' },
    { n: 'CODING_TOOL_INTEGRATIONS', desc: 'Coding tools turned on', grp: 'Environments and tools', v: 'lathe plumb', d: '', type: 'name-list', owner: 'agent-integration', src: 'shared', store: 'Git', applies: 'yard init', scopes: ['yard', 'host', 'shared'], syncable: true, tab: 'apps', where: 'Changed in Apps' },
    { n: 'CODING_TOOL_GIT_APPROVAL', desc: 'Ask before a coding tool uses Git', grp: 'Environments and tools', v: 'prompt', d: 'off', type: 'string', en: ['off', 'prompt'], owner: 'agent-integration', src: 'shared', store: 'Git', applies: 'yard init', scopes: ['yard', 'host', 'shared'], syncable: true },
    { n: 'ALLOWS_HOST_ACCESS', desc: 'Let the yard reach services of its host', grp: 'Yard', v: 'false', d: 'false', type: 'boolean', owner: 'yard-runtime', src: 'default', store: '', applies: 'yard init', scopes: ['yard'], syncable: true },
    { n: 'HOST_LINKS', desc: 'Host folders linked into the yard', grp: 'Environments and tools', v: '2 lines', d: '2 lines', type: 'link-list', owner: 'agent-integration', src: 'default', store: '', applies: 'yard init', scopes: ['yard', 'host'], syncable: false },
    { n: 'agents/lathe/settings.json', desc: 'Settings file of Lathe', grp: 'Environments and tools', v: 'file', d: '', type: 'regular-file', kind: 'file', owner: 'agent-integration', src: 'host', store: 'local', applies: 'config apply', scopes: ['yard', 'host', 'shared'], syncable: true }
  ];

  /* Environments: the profiles that are neither an app (herdr, orca) nor a coding tool. */
  const profiles = [
    { n: 'default', sel: true, conv: 'Ready', st: 'ok', why: 'explicit selection · local overrides' },
    { n: 'android', sel: true, conv: 'Needs setup', st: 'attn', why: 'explicit selection · local overrides', prov: true },
    { n: 'github', sel: false, conv: 'Off', st: 'stopped', why: 'not selected', gh: true },
    { n: 'test-vms', sel: false, conv: 'Not available on this host', st: 'stopped', why: 'dedicated-role-required', off: true }
  ];

  /* Apps that open a yard. kind is the connect kind Veranda implements; a new app is a new entry here. */
  const apps = [
    { id: 'herdr', name: 'Herdr', what: 'Agent workspace', kind: 'ssh-machine' },
    { id: 'orca', name: 'Orca', what: 'Agent workspace', kind: 'pairing-link', port: 6768 },
    { id: 'code', name: 'VS Code', what: 'Editor', kind: 'editor-remote' }
  ];
  const appDefaults = {
    'local/default': { herdr: 'connected' },
    'atlas/default': { herdr: 'connected', orca: 'connected' },
    'atlas/web': { herdr: 'connected' },
    'atlas/android': { orca: 'connected' },
    'quarry/default': { herdr: 'connected' }, 'quarry/web': { herdr: 'connected' },
    'harbor/default': { herdr: 'connected' }
  };
  const tools = [
    { id: 'lathe', name: 'Lathe', on: true },
    { id: 'plumb', name: 'Plumb', on: true },
    { id: 'chisel', name: 'Chisel', on: false }
  ];

  /* ---------- shared settings across hosts ----------
     rows: settings that allow the shared scope and can be kept in the repository.
     def: what a host has when a scene says nothing else. src is where the value in force comes from:
     'shared' the shared value, 'exc' the host's own layer in the repository, 'own' saved on the host only,
     'default' the built-in default. shv is the value written in the shared layer. */
  const GA = 'CODING_TOOL_GIT_APPROVAL';
  const shared = {
    rows: [GA, 'CODING_TOOL_INTEGRATIONS', 'YARD_IMAGE', 'DEV_USER', 'agents/lathe/settings.json'],
    def: {
      [GA]: { v: 'off', src: 'default' },
      CODING_TOOL_INTEGRATIONS: { v: 'lathe plumb', src: 'shared' },
      YARD_IMAGE: { v: 'images:debian/13', src: 'default' },
      DEV_USER: { v: 'dev', src: 'default' },
      'agents/lathe/settings.json': { v: 'file', src: 'shared' }
    },
    shv: { CODING_TOOL_INTEGRATIONS: 'lathe plumb', 'agents/lathe/settings.json': 'file' },
    /* kept per host by nature: no shared scope, or not allowed in the repository */
    perHost: [
      ['SSH_PORT', 'Port for connecting to the yard', 'scope'],
      ['WEB_PREVIEW_HOST_PORT', 'Port for web previews', 'scope'],
      ['LIMITS_MEMORY', 'Memory limit', 'scope'],
      ['EMULATOR_POOL_SIZE', 'Emulator slots', 'scope'],
      ['HOST_LINKS', 'Host folders linked into the yard', 'local']
    ],
    perHostVals: { SSH_PORT: ['2222', '2230', '2240', '2250'], WEB_PREVIEW_HOST_PORT: ['32231', '32240', '32231', '32231'], LIMITS_MEMORY: ['8GiB', '16GiB', '32GiB', '16GiB'], EMULATOR_POOL_SIZE: ['2', '4', '4', '2'], HOST_LINKS: ['2 lines', '2 lines', '1 line', '2 lines'] },
    repo: 'git@git.example:config/subyard-config.git'
  };
  const pairCells = { [GA]: { local: { v: 'prompt', src: 'own', at: 'host' } }, YARD_IMAGE: { atlas: { v: 'images:debian/13', src: 'exc' } } };
  const sameCells = { [GA]: { local: { v: 'prompt', src: 'shared' }, atlas: { v: 'prompt', src: 'shared' } }, YARD_IMAGE: pairCells.YARD_IMAGE };
  shared.scenes = {
    pair: { tag: 'pair', none: [], cells: pairCells },
    some: { tag: 'some', none: [], cells: pairCells },
    offline: { tag: 'offline', none: [], cells: Object.assign({}, pairCells, { [GA]: { local: pairCells[GA].local, lab: { v: 'off', src: 'default' } } }) },
    override: { tag: 'override', none: [], shv: { [GA]: 'prompt' }, exp: { atlas: true },
      cells: { [GA]: { local: { v: 'prompt', src: 'shared', applied: true }, atlas: { v: 'prompt', src: 'shared', applied: true, yards: { web: { v: 'off', src: 'own' } } } }, YARD_IMAGE: pairCells.YARD_IMAGE } },
    same: { tag: 'pair', none: [], shv: { [GA]: 'prompt' }, cells: sameCells },
    changed: { tag: 'changed', none: [], shv: { [GA]: 'off' },
      cells: { [GA]: { local: { v: 'prompt', src: 'shared', beh: true }, atlas: { v: 'off', src: 'shared', applied: true } }, YARD_IMAGE: pairCells.YARD_IMAGE } },
    first: { tag: 'first', none: ['local', 'atlas'], shv: { CODING_TOOL_INTEGRATIONS: null, 'agents/lathe/settings.json': null },
      cells: { [GA]: { local: { v: 'prompt', src: 'own', at: 'host' } }, CODING_TOOL_INTEGRATIONS: { local: { v: 'lathe plumb', src: 'own', at: 'host' }, atlas: { v: 'lathe plumb', src: 'own', at: 'host' } }, 'agents/lathe/settings.json': { local: { v: 'file', src: 'own', at: 'host' }, atlas: { v: 'file', src: 'own', at: 'host' } } } },
    one: { tag: 'one', none: ['local'], cells: { [GA]: { local: { v: 'prompt', src: 'own', at: 'host' } }, CODING_TOOL_INTEGRATIONS: { local: { v: 'lathe', src: 'own', at: 'host' } } } },
    join: { tag: 'join', none: ['quarry'], shv: { [GA]: 'prompt' }, join: 'quarry',
      cells: { [GA]: { local: { v: 'prompt', src: 'shared' }, atlas: { v: 'prompt', src: 'shared' }, quarry: { v: 'off', src: 'own', at: 'host' } }, CODING_TOOL_INTEGRATIONS: { quarry: { v: 'lathe', src: 'default' } }, YARD_IMAGE: { atlas: { v: 'images:debian/13', src: 'exc' }, quarry: { v: 'images:debian/12', src: 'own', at: 'host' } } } },
    many: { tag: 'many', none: [], shv: { [GA]: 'prompt' },
      cells: { [GA]: { local: { v: 'prompt', src: 'shared' }, atlas: { v: 'prompt', src: 'shared' }, quarry: { v: 'off', src: 'exc' }, harbor: { v: 'off', src: 'own', at: 'host' }, lab: { v: 'prompt', src: 'shared' }, birch: { v: 'prompt', src: 'shared' },
          ember: { v: '', src: 'default', old: true }, fjord: { v: 'off', src: 'default', beh: true, why: 'gitnet' }, glade: { v: 'prompt', src: 'shared', applied: false }, forge: { v: 'prompt', src: 'shared' } },
        YARD_IMAGE: { atlas: { v: 'images:debian/13', src: 'exc' }, harbor: { v: 'images:debian/12', src: 'own', at: 'host' } },
        CODING_TOOL_INTEGRATIONS: { ember: { v: 'lathe', src: 'own', at: 'host' } } } }
  };

  /* ---------- notes per scene ---------- */
  const N = {
    hosts: ['Hosts and yards: the root page',
      ['A list of the environment, not a feed. A state stands at the object it belongs to: a yard shows its state and the number of its problems, a host shows waiting shared settings and a conflict of secrets.',
       'Each mark of a host leads to its section.',
       'The only actions in a row are Start and Stop of the yard itself. Projects are not opened from here.']],
    large: ['Many hosts: 6 hosts, 20 yards',
      ['Rows become one line when there are more than twelve yards. Filters: Running, Stopped, With problems.',
       'Hosts fold in the navigator; the field above filters yards by name.',
       'An unreachable host shows its yards as they were at its last answer in this session, without actions.',
       'Saved hosts are read in the background with a limit on simultaneous connections, so that the page is complete soon after the start.']],
    host: ['Host: overview and checks',
      ['Sections of a host: Overview, Settings, Repository, Keys and secrets, Network. A section with nothing in it stays hidden: a new computer with one yard shows only Overview and Settings.',
       'Checks speak plain words. The name of the source is visible only with “Show advanced details”.',
       'The host menu has “Update Subyard…” and an Advanced submenu with a terminal.']],
    yard: ['Yard: checks and projects',
      ['Order of the checks: Apps, Projects, Problems, Settings, Environments, Network.',
       'Problems come from <code>yard.readiness</code>. Veranda words each known finding itself and shows a general text for the others. A button appears only when the finding carries a <code>repair</code>. A security finding has no details: the host does not send them.',
       'A project row keeps VS Code first and the terminal second.',
       'Details are folded. Host ID, image, port and yard ID appear only with “Show advanced details”.']],
    search: ['Search',
      ['<span class="kbd">Ctrl</span>+<span class="kbd">K</span> from anywhere. <span class="kbd">↑</span><span class="kbd">↓</span> choose, <span class="kbd">Enter</span> opens, <span class="kbd">Esc</span> closes.',
       'It finds hosts, yards, their sections and settings, a setting by its description and by its name. It finds no projects and starts nothing.']],

    journey: ['From “Herdr shows nothing” to a connected yard',
      ['Click through: “Apps: none connected” → Apps → the Herdr switch → plan → Connect → Open Herdr.',
       'The key of the yard comes from the host over the pinned connection, so there is no question about it.',
       'Turning Herdr on in a ready yard normally needs no administrator password.',
       'When Herdr is not installed here, the row offers “Get Herdr” and then “Check again” (scene “Not connected, app missing”).']],
    apps: ['Apps of a yard',
      ['One row per app, always the same shape: name and switch, one sentence with at most one main button, then a line of checks.',
       'The switch controls the service in the yard. VS Code has none: nothing runs in the yard for it.',
       'The number of passed checks is not shown. The list holds only failed checks and those that Veranda makes itself on this computer. A failed check has one cause and at most one button.',
       'The words “ADE”, “integration” and “profile” do not appear. Rows and actions come from <code>resource.list</code>; a new app is data, not a new screen.']],
    'apps-off': ['Apps: nothing turned on',
      ['A new yard looks like this, and this is why Herdr is empty after an installation.',
       'The switch opens an ordinary plan. For Orca it can need the administrator password to open a port.']],
    'apps-working': ['Apps: being set up',
      ['The row shows the progress and “Details” opens the steps. The operation lives in the bar at the bottom and survives navigation.']],
    'apps-ready': ['Apps: on but not connected; app missing on this computer',
      ['Herdr: the service in the yard is ready and Herdr on this computer does not know the yard. One main button: Connect.',
       'Orca: the app was not found here. “Get Orca” opens the download page; after the installation “Check again” is enough.',
       '“Not connected” is a step not taken yet, not a problem: the line of checks still says “No problems found”.']],
    'apps-attn': ['Apps: attention needed',
      ['The sentence of a row names the first failed check, and the button repairs it.',
       'Herdr: the cause and the repair come from a finding of <code>yard.readiness</code>.',
       'Orca: Veranda itself tests from this computer whether the port answers. There is no button, because Veranda cannot change the rules of Tailscale.',
       'VS Code: the extension is installed by one fixed action.']],
    'apps-attn2': ['Apps: an old entry; a server without Tailscale',
      ['Herdr: the yard was created anew and Herdr still has the entry of the earlier one. “Replace the old entry” shows it before replacing it. Veranda never replaces an entry silently.',
       'Orca connects only through Tailscale. The row says so in one sentence, without a button.']],
    'apps-projects': ['Apps: projects missing; service down',
      ['Herdr has not registered all projects of the yard. “Refresh projects” plans the <code>sync</code> action of the app.',
       'Orca is turned on but does not run. “Start Orca” opens a plan.']],
    'apps-vm': ['Apps: the yard is a virtual machine',
      ['Herdr works with container yards only. The reason comes from <code>unsupported</code> in <code>resource.list</code>; there is no button.',
       'Orca is on in the yard and not installed here. Veranda cannot see apps on other computers and says so.']],
    'apps-stopped': ['Apps: the yard is stopped',
      ['While the yard is stopped the state of its apps is unknown. The rows offer to start it and show nothing as passed.']],
    'apps-remote': ['Apps on a computer without Subyard',
      ['The yard is on a server and this computer has no Subyard. Connect first asks the server to accept the key of this computer (<code>access add</code>, a plan with the fingerprint), then adds the yard to Herdr.',
       'The SSH connection goes through the server: <code>session.prepare</code> with kind <code>ssh</code> gives the user, the relay port and the pinned key of the yard.',
       'Not tested: that Herdr accepts a machine added by another program. This is the first step of the connect task.',
       'VS Code on such a computer needs only the same permission for the key.']],
    'apps-orca': ['Apps: pairing Orca',
      ['The link comes once through a protected stream and is never shown. It works only when the yard’s Orca has a Tailscale address.',
       'Not tested: that Orca accepts the link directly from another program. If it does, the copy step goes away. Until then the button copies a secret for one paste into one field, and Veranda clears the clipboard after a minute.',
       'Issuing the link restarts Orca in the yard and ends the agents inside its service. The plan says so.']],

    'first-run': ['First run: where the yards will be',
      ['One assistant, one question per screen. The bar names the steps: Where, Install, Check, Create, Connect. No step shows a command.',
       'The step is skipped when Subyard is found here. Veranda also looks for <code>yard</code> in <code>~/.local/bin</code>.',
       'Click through both ways: “This computer” and “A server”.']],
    'fr-install': ['First run: installing Subyard',
      ['One fixed action: known release address, verified files, no text supplied by the interface.',
       'The list “This will” comes from the installer (<code>--check --json</code>). The installation itself needs no administrator rights.',
       'After Install there are three lines: download, verification, installation.']],
    'fr-check': ['First run: checking the computer',
      ['The list comes from <code>host.check</code>, which also answers before a yard exists. It passes by itself and stops only at a failure.',
       'Veranda words the findings by their keys. “Missing now, the first yard adds it” is not a failure.']],
    'fr-check-fail': ['First run: a check failed',
      ['The step names the cause and has one button. No command.']],
    'fr-create': ['First run: the first yard',
      ['Apps found on this computer are already chosen. A yard without them would be the “empty Herdr” again.',
       'An app that is missing offers its download page. The assistant still reaches the end; Apps does the rest later.']],
    'fr-password': ['First run: administrator password',
      ['The dialog lists the steps that need administrator rights. The password is typed once for the operation and not remembered.']],
    'fr-restart': ['First run: restart',
      ['Shown only when the result carries the follow-up <code>host-reboot-required</code> or <code>new-login-required</code>. Veranda remembers the step and continues after the login.']],
    'fr-connect': ['First run: connecting Herdr',
      ['The last step does what Connect does in Apps.']],
    'fr-done': ['First run: the yard is in Herdr',
      ['Every button leads to the new yard, not to an overview of the host.',
       'The user decides four things: where, the installation, the plan, the password. A server adds its address and the confirmation of its key.']],
    'fr-server': ['First run: address of the server',
      ['Only the address is typed. Then follow the key of this computer, the key of the server and the installation there.']],
    'fr-server-nokey': ['First run: a key for this computer',
      ['Veranda starts the system tool that creates the key and never reads its private part.',
       'One step stays outside Veranda: pasting the public key into the web console of the provider. A key is copied, not a command.']],
    'fr-server-key': ['First run: key of the server',
      ['The text says where the fingerprint can be seen without a terminal: in the console of the provider, or on a computer that already uses this server.',
       'The button that accepts the key does not get the focus.']],
    'fr-server-password': ['First run: administrator password of a server',
      ['The dialog appears after the plan, and only when the plan says that this account needs a password there. The password goes through a protected stream and is used once.',
       'Type <code>wrong</code> to see the refusal. Veranda cannot tell a wrong password from a server that asks for a one-time code, and the text says both.',
       'Each further try is a new plan that the user starts. Veranda never repeats by itself: a server can lock an account after several failures.']],
    'fr-server-install': ['First run: installing on a server',
      ['The same action as on this computer, over the pinned SSH connection.']],

    settings: ['Settings of a yard',
      ['The title of a row is the description from the host (<code>summary</code>). The name of the setting comes second and is found by the search. A setting without a description shows its name.',
       'Only changed values are listed at first. Source, storage and owner appear with “Show advanced details”.',
       'Apps, environments and coding tools are changed in their own sections, not as raw settings.']],
    'setting-edit': ['Editing one setting',
      ['The chain shows which value is in force and which are hidden. Reset says what the value will be afterwards.',
       '“Save to” offers only the allowed scopes. An ordinary plan follows.']],
    'setting-file': ['A file setting: cannot do this yet',
      ['The standard block instead of a command: what is not possible, that a newer Subyard is needed, “Save report”.',
       'With “Show advanced details” a third line holds the command.']],
    'host-settings': ['Settings of a host',
      ['The same screen for the host: its own values and those for all hosts.',
       'The scope is always the object selected in the navigator.']],
    envs: ['Environments of a yard',
      ['The profiles without the apps and the coding tools: one thing has one switch.',
       'Ticks collect a draft and “Review change” asks for a plan. Each profile is turned on or off by itself; Veranda never saves a full list, because that hides the choices made for the host or for all hosts.',
       'Setting an environment up is a separate operation. GitHub needs a connection on the host: the row leads to the form.']],
    'add-project': ['Adding a project',
      ['Three ways: a Git address, a folder of this computer, a folder of the host used in place (only for a yard on this computer).',
       'Copying a folder is marked: how a client outside Subyard sends the bytes is not verified. The first version offers the Git address.',
       'For a private repository the dialog leads to the GitHub connection.']],
    repo: ['Shared settings of a host: Repository',
      ['The main rows use no Git words; those are in Details.',
       'History and Refresh come from <code>host.sync.history</code>. Refresh asks the Git server and changes nothing.']],
    'repo-connect': ['Connecting a settings repository',
      ['An address without credentials. Git signs in with the means of the host; Veranda stores nothing.',
       'The name of the computer and the empty repository are marked “verify flag”: the contract has a request fixture only for the plain address. Confirm <code>--host-id</code> and <code>--init</code> on a released engine first.']],
    'repo-diverged': ['The settings of a host and the shared copy have diverged',
      ['Both sides are shown in plain words.',
       'One button: take the shared version and set the own one aside. The changes stay on this host and nothing is deleted. The other way round is not offered, because it would overwrite changes of other hosts.',
       'Veranda sends the action only from the <code>repair</code> that the host offers with its refusal.']],
    trust: ['Keys and secrets of a host',
      ['Two groups: the computers that the host trusts and the secrets stored on it. Values never appear.',
       '“Servers this host knows” is the list of the host (<code>host.list</code>), not the navigator of Veranda. Add, rename, replace the key and remove are plans of the host.',
       'Fingerprints and the class of the last failure come from <code>credential.status</code>.']],
    secret: ['Entering a secret',
      ['Either a hidden field or a file, never both. Below it stands where the secret is stored and which yards see it, from the plan.',
       'The bytes go through a protected stream after the confirmation, never as an RPC parameter. A failure after that means “unknown”: read the list before trying again, or a second record appears.']],
    github: ['Connecting GitHub',
      ['Fields and labels come from <code>setup</code> in <code>profile.list</code>. The plan comes first, then the key file through the same protected stream.',
       'Connecting does not turn the environment on for a yard; that is a second plan.',
       'After success Veranda offers to delete the downloaded key file.']],
    'trust-revoke': ['Revoking trust',
      ['A plan that needs attention: the focus is on Discard and the button has the destructive style.',
       'The consequences come from the host: revoking does not take back secrets that were already read.']],
    'subyard-add': ['Adding a server to the list of the host',
      ['The consequences of the plan name the fingerprint. The focus is on Discard.']],
    network: ['Network of a host: separation and links',
      ['The state comes from <code>network.status</code>. While it is <code>unknown</code>, “Apply again” is not offered.',
       'The section is hidden for a host with one yard and no links.']],
    'yard-invalid': ['The settings of a yard do not load',
      ['The screen names the setting, the cause and the next step, from <code>settings.validate</code>. The button opens that setting.',
       'The other yards of the host work as usual. <code>next</code> in the answer can hold a command and is not shown as the way out.']],

    'op-plan': ['Reviewing a plan',
      ['Three plain facts on top: can it be undone, what changes, is the administrator password needed. The third comes from <code>privilege</code>; a plan without it says “may be asked”.',
       'Classes, digest and steps with identifiers are in Details.',
       'The button names the action. The destructive style is only for plans that cannot be undone or that destroy something.']],
    'op-password': ['Administrator password',
      ['A modal dialog over the operation: its name, the steps with administrator rights, one field. There is no “remember”.',
       'The password goes from the dialog to <code>sudo</code> and reaches no frame, log or store.',
       'Type <code>wrong</code> to see the refusal: the field is cleared, and the operation has not failed until Cancel. Subyard closes an unanswered dialog after two minutes.']],
    'op-run': ['Running',
      ['The dialog is closed. The operation lives in the bar at the bottom and survives navigation.',
       'RPC reports only the start and the end. Marks for single steps need new events and are outlined in Details.']],
    'op-fail': ['A failed operation',
      ['Each cause is a sentence with a button built from the typed <code>repair</code>. A cause without a repair has no button.',
       '“Save report” writes a file for support. No commands.']],
    'op-unknown': ['Unknown outcome',
      ['The connection broke after the host had accepted the plan. Veranda does not know the result and does not repeat the operation.',
       'The only main action is “Refresh state”.']],

    connect: ['Connecting a server: address',
      ['The three steps are visible from the start. Only the address is typed.',
       'Try <code>198.51.100.7</code> to see “unreachable”.']],
    'connect-nokey': ['Connecting a server: no key',
      ['When this computer has no key, Veranda offers to create one and says where the public part goes.']],
    'connect-key': ['Connecting a server: its key',
      ['The fingerprint is split into groups for comparison. The text says where to see it without a terminal.',
       'The button that accepts the key does not get the focus.']],
    'connect-done': ['Connecting a server: checks',
      ['One line per check: key, sign-in, version of Subyard, yards found.']],
    'connect-nosubyard': ['The server has no Subyard',
      ['The checks stop at the cause and offer one button: “Install Subyard…”.']],
    'connect-old': ['Subyard on the server is too old',
      ['Such a server opens no session, so there is no plan. The same fixed installation action updates it.']],
    install: ['Installing Subyard',
      ['One dialog for the installation and for updating a host that is too old: what changes, three lines of progress, the result.']],
    'no-subyard': ['No Subyard on this computer',
      ['A laptop without its own Subyard that manages a server is an ordinary setup. The button opens the assistant at the installation.']],
    'err-key': ['The key of the server changed',
      ['Both fingerprints stand side by side. Yards and sections of the host are hidden until the decision.']],
    'err-unreachable': ['The host is unreachable',
      ['What happened, what Veranda does not do (it does not retry by itself) and what to press. The code is folded in “Details for support”.']],
    'err-missing': ['The yard is gone',
      ['The saved selection points to a yard that the host no longer has. Nothing is created silently.']]
  };
  /* shared settings across hosts */
  Object.assign(N, {
    'sh-overview': ['Overview: one setting differs',
      ['“Shared settings” is a row of the navigator beside “Hosts and yards”, because it belongs to no single host. It appears when there are two or more hosts with Subyard.',
       'Rows are the settings that can be shared, columns are the hosts. A cell has the value in force and where it comes from: shared, own, exception, default.',
       'Veranda reads each host itself (<code>settings.list</code> for each yard, <code>host.sync.status</code>).',
       'Each row that needs attention has one action, which opens a plan of that host.']],
    'sh-setting': ['One setting on all hosts',
      ['On top the result in one sentence. Below the hosts, each with its own action; a host unfolds to its yards.',
       'With “Show advanced details” all seven layers with their files appear: which one is in force and which are hidden.']],
    'sh-make': ['Which value, on which hosts',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The values are those that exist on the hosts; each says where it is now. Each host says what changes for it.',
       'While all hosts are chosen, there is no question about the others.']],
    'sh-review': ['One review before the start',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The whole intent: who saves the shared value, what is removed on each host, in how many yards it is applied. The heading has the number of confirmations.',
       'This is not a plan of Subyard. Each host makes its own plan for its step; a plan belongs to one host and lives five minutes.',
       'Applying in a yard applies everything that waits there, not only this setting.']],
    'sh-run': ['Host by host',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'Each step has its own plan, confirmed once. Press to the end.',
       'Order: save the shared value; then each host receives, removes its value in the way and applies. After each step Veranda reads the host again.',
       'Applying in several yards is one confirmation here and as many plans as there are yards.']],
    'sh-done': ['Same everywhere',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       '“In line: 2 of 2” appears only because both hosts were read after their last step and the value is applied.',
       'Veranda does not see or restart open sessions; one sentence says that they keep the old rule.']],
    'sh-some': ['Only some hosts',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'Subyard has no value for a group of hosts: a value is for all connected hosts or for one. The dialog says so and offers two ways.',
       'First: share the value, and hosts not chosen keep theirs as exceptions, visible on every computer. A host that connects later gets the shared value.',
       'Second: do not share, and save the value on each chosen host.',
       'Veranda keeps no groups of its own.']],
    'sh-some-review': ['Only some hosts: review',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The host that is not chosen goes first: it writes its exception before the shared value exists, so its value in force never changes.',
       'After that this computer is one change behind. Its save receives that change in the same plan (<code>config set --git --pull</code>).',
       'When the host that is not chosen is unreachable, the review warns that the shared value can reach it before its exception.']],
    'sh-some-run': ['Only some hosts: steps',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The step of this computer says that it also receives, and that this changes no value in force.',
       'When the exception cannot be written, the shared value is not saved: otherwise that host would take it.']],
    'sh-override': ['A value in the way',
      ['The shared value was received, but yard web on the server has its own. It is stronger, so the host says “Yard differs”.',
       '“Use shared value…” removes it by a plan of that host and applies the shared one. Six layers can be in the way; all are visible with “Show advanced details”.']],
    'sh-offline': ['One host is unreachable',
      ['An unreachable host never counts as the same: its cell has the last value in grey and “Unknown”, the row says “unknown on 1”.',
       'Columns stay up to three hosts. Beyond that each host is a glyph with a short name, and the counts are in words.']],
    'sh-offline-review': ['Unreachable host: review',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The other hosts go to the end; this one says “when it answers” and stays unknown.',
       'Press Start and go through: the result is “3 of 4”.']],
    'sh-partial': ['Partial result',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The server could not receive; the laptop is in line, and both are said. A failure of one host stops only that host.',
       'The reason is typed (<code>config-git-*</code>). A locked key can also be reported as a failed sign-in, so the text for “auth” names both.',
       'Entering the passphrase of the key is still missing in Subyard. Veranda does not lend the key of this computer to a host.',
       '“Try again…” makes a new plan.']],
    'sh-continue': ['Continue later',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'The page can be left. The overview shows the truth: the shared value is saved, the server has not received it.',
       'What is left is worked out from the answers of the hosts, not from a log, so the list is the same after a restart.']],
    'sh-first': ['First setup: no shared repository yet',
      ['One sentence says what it is for, and there is one step to take. Secrets never go into the shared settings.']],
    'sh-first-setup': ['First setup: assistant',
      ['It asks for the address of an empty private repository and for the hosts. The user creates the repository at the Git service; Subyard does not.',
       'The first host starts the list and the others connect. No value changes: what a host has saved stays stronger.',
       'The first connection to an empty repository needs <code>--init</code>, which no request fixture covers. Confirm it on a released engine first.']],
    'sh-one': ['Only one host has the repository',
      ['The Hosts tab: who follows the shared settings. A host that is not connected has one button.',
       '“Up to date” is as of the last look. “Check now” reads <code>host.sync.history</code> with <code>refresh</code>.']],
    'sh-join': ['A host with its own values joins',
      ['<b>The lists are not built:</b> Veranda does not show in advance what changes and what stays. The plan of the host says what arrives.',
       'A value of its own stays, because it is stronger. Afterwards each such setting has “Use shared value…”.']],
    'sh-changed': ['The shared value was changed later on one host',
      ['The server has the new value and the laptop has not received it: “not received on 1”.',
       'When and on which host comes from the history. The host is a statement of the commit, not proof.',
       'Two ways: receive the new value here, or keep the value of this host.']],
    'sh-stop': ['Stop sharing a setting',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'Each host keeps the value as its own, or all go back to the default.']],
    'sh-stop-review': ['Stop sharing: review',
      ['<b>Not built.</b> Veranda changes one host at a time, each with its own plan from its row.',
       'Each host writes the value as its own first; then the shared one is removed. No value in force changes.',
       'This computer goes last: the host that saved last has the newest settings and removes the shared value without receiving again.',
       'The other hosts need no receive; they take the removal with their next one.']],
    'sh-many': ['Ten hosts',
      ['Glyphs without names, in the order of the navigator; the tooltip names the host.',
       'On the page of a setting the hosts that need attention come first. One host has an older Subyard that does not know the setting and is offered the update.']],
    'sh-hosts': ['Hosts of the shared settings',
      ['Who is connected, who is behind, who is unreachable. A row leads to Repository of that host.']]
  });
  N['op-password-wrong'] = N['op-password'];
  return { fleets, settings, profiles, apps, appDefaults, tools, shared, notes: N };
})();
