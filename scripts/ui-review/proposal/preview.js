// SPDX-License-Identifier: Apache-2.0
// This page renders only authored fictional scenes. No product transport is loaded.
const params = new URLSearchParams(location.search);
const screen = document.getElementById('screen');
const scene = document.getElementById(params.get('screen')) || document.getElementById('help-home');
const area = scene.dataset.area;
const active = scene.id;
const chosen = params.get('mode');
let mode = chosen === 'light' || chosen === 'dark' ? chosen : (localStorage.getItem('airk-design-mode') === 'light' ? 'light' : 'dark');
const control = document.querySelector('#theme');
document.body.dataset.airkAppearance = mode;
document.querySelector('#app-name').textContent = 'AIRK ' + area;
document.title = scene.dataset.title + ' · AIRK ' + area;
control.setAttribute('aria-checked', String(mode === 'dark'));
function reflectContrast() {
  const highContrast = document.body.matches('.vscode-high-contrast, .vscode-high-contrast-light');
  control.disabled = highContrast;
  document.querySelector('#contrast-note').hidden = !highContrast;
}
reflectContrast();
new MutationObserver(reflectContrast).observe(document.body, {attributes: true, attributeFilter: ['class']});
function applyMode(value) {
  mode = value === 'light' ? 'light' : 'dark';
  document.body.dataset.airkAppearance = mode;
  control.setAttribute('aria-checked', String(mode === 'dark'));
  params.set('mode',mode);
  history.replaceState(null,'','?' + params);
  for (const link of document.querySelectorAll('a[href^="?"]')) {
    const dest = new URL(link.href);
    dest.searchParams.set('mode',mode);
    link.href = dest.search;
  }
}
control.addEventListener('click', () => {
  const next = mode === 'dark' ? 'light' : 'dark';
  localStorage.setItem('airk-design-mode', next);
  applyMode(next);
});
window.addEventListener('storage', event => {
  if (event.key === 'airk-design-mode') applyMode(event.newValue);
});
screen.append(scene.content.cloneNode(true));
const url = key => '?screen=' + key + '&mode=' + mode;
const title = id => document.getElementById(id).dataset.title;
const nav = document.querySelector('nav');
const icons = {
  indexes:'M3 5h18v5H3zM3 14h18v5H3z', jobs:'M3 12h4l3-8 4 16 3-8h4',
  agents:'M5 8h14v12H5zM12 3v5M9 12h.01M15 12h.01M9 16h6',
  service:'M4 7h16M4 17h16M8 4v6M16 14v6', workspace:'M3 5h7l2 3h9v12H3z',
  records:'M5 3h9l5 5v13H5zM14 3v6h5M8 13h8M8 17h6',
  scoring:'M4 19h16M6 15v-3M12 15V8M18 15V4',
  workbench:'M10.5 3a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15M16 16l5 5',
  evidence:'M12 2 3 6v6c0 5 9 10 9 10s9-5 9-10V6zM8 12l3 3 5-6',
  help:'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M9 9a3 3 0 1 1 4 3c-1 .5-1 1-1 2M12 17h.01',
};
function group(label, entries) {
  const section = document.createElement('section');
  section.innerHTML = '<h2>' + label + '</h2>';
  for (const [id, name, pic] of entries) {
    const link = document.createElement('a');
    link.href = url(id);
    const selected = id === active
      || (id === 'indexes' && ['success','error','reindex','indexes-empty'].includes(active))
      || (id === 'help-results' && active === 'help-empty');
    if (selected) {link.className = 'active'; link.setAttribute('aria-current','page');}
    link.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="' + icons[pic || id] + '"/></svg>' + name;
    section.append(link);
  }
  nav.append(section);
}
if (area === 'Help') {
  group('Help', [['help-home','Help home','help'],['help-article','Getting started','records'],['help-results','Search guides','workbench']]);
  group('Topics', [['indexes','Indexes and sources'],['workbench','Search and evidence'],['agents','Agent connections']]);
} else if (area === 'Management') {
  group('Manage', ['indexes','jobs','service','agents'].map(id => [id,title(id)]));
  group('Settings', ['workspace','records','scoring'].map(id => [id,title(id)]));
} else {
  group('Workbench',[['workbench','Search'],['evidence','Evidence desk'],['records','Local records']]);
  group('Manage',[['indexes','Indexes and sources'],['jobs','Jobs and logs'],['agents','Agents']]);
}
group('Open', [...(area === 'Workbench' ? [] : [['workbench','Workbench']]), ...(area === 'Management' ? [] : [['indexes','Management']]), ...(area === 'Help' ? [] : [['help-home','Help','help']])]);
const homeScene = {Help: 'help-home', Management: 'indexes', Workbench: 'workbench'}[area];
const homeLink = [...nav.querySelectorAll('a')].find(link => new URL(link.href).searchParams.get('screen') === homeScene);
homeLink.dataset.home = homeScene;
homeLink.setAttribute('aria-label', area + ' home · ' + homeLink.textContent.trim());
document.querySelector('#rail-foot').innerHTML = area === 'Workbench'
  ? '<div class="railfoot-title">Active workspace</div><strong>Coastal Atlas</strong><small>2 readable folders</small><nav aria-label="Workspace folders"><a href="'+url('workbench')+'">▾ &nbsp; Coastal Atlas</a><a href="'+url('evidence')+'">&nbsp; ▸ &nbsp; Survey guides</a><a href="'+url('workbench')+'">▸ &nbsp; Harbor Handbook</a></nav>'
  : '';
document.querySelector('#breadcrumb').innerHTML = (area === 'Workbench'?'Coastal Atlas':area) + '<i>/</i><b>' + scene.dataset.title + '</b>';
function fill(selector, html) { const el = screen.querySelector(selector); if (el) el.innerHTML = html; }
fill('[data-index-heading]', '<div class="headrow"><h1>Indexes and sources</h1><button class="primary">+ Add a folder</button></div><p class="lead">Manage the folders AIRK can search.</p>');
const names = ['Coastal Atlas','Harbor Handbook','Field Notes'];
const rows = names.map((name,i) => {
  const rebuild = active === 'reindex' && i === 2;
  const queued = active === 'success' && i === 2;
  const status = rebuild ? 'Rebuild required' : queued ? 'Queued' : 'Ready to search';
  const action = rebuild ? 'Review rebuild' : queued ? 'View job' : 'Open Workbench';
  const files = rebuild || queued ? '—' : [248,86,100][i];
  return '<tr'+(i===0?' class="selected-row"':'')+'><td>'+name+'</td><td>Projects / '+name+'</td><td><em class="'+(rebuild||queued?'warn':'ok')+'">'+status+'</em></td><td>'+files+'</td><td><a data-go="'+(rebuild?'reindex':queued?'jobs':'workbench')+'">'+action+' →</a></td></tr>';
});
fill('[data-library]', '<div class="sectionhead"><h2>Index library</h2><span>3 indexes</span></div><table><thead><tr><th>Index</th><th>Source folder</th><th>Status</th><th>Indexed files</th><th>Action</th></tr></thead><tbody>'+rows.join('')+'</tbody></table>');
fill('[data-help-footer]', '<span>AIRK 1.8.230</span><a>Report a problem ↗</a>');
fill('[data-technical]', '<summary>Technical details</summary><p>Fictional review example</p><pre></pre>');
const detail = screen.querySelector('details pre');
if (detail) detail.textContent = JSON.stringify(active==='error' ? {folder:'Projects / Lighthouse Archive', result:'Folder could not be read'} : {folder:'Projects / Field Notes', result:'Queued for indexing'},null,2);
fill('[data-conversation]', '<div class="conversation"><div class="sectionhead"><h2>Agent conversation</h2><select aria-label="Selected agent"><option>Codex</option></select></div><dl><dt>Can read</dt><dd>Coastal Atlas, Harbor Handbook</dd><dt>Can edit</dt><dd>Coastal Atlas</dd></dl><div class="tabs"><b>Conversation</b><span>Context</span><span>Activity</span></div><h3>Start a conversation</h3><p>Choose a passage to share. You can review the message and excerpts before sending.</p><div class="compose"><textarea aria-label="Message" placeholder="Ask about this workspace…"></textarea><button disabled>Preview message</button></div></div>');
const guides = {
  passage: ['Search an indexed folder','Find a passage and check where it came from.','Choose your workspace','Open Workbench and select the folders to search.','Inspect a result','Enter a question and open the file location beside a matching passage.','Open Workbench','workbench'],
  connect: ['Connect an agent','Choose a client and review which folders it can read.','Choose an installed client','Open Agents and select Connect or Review repair.','Review its access','Check its sign-in and the named folders before confirming the connection.','Open Agents','agents'],
  jobs: ['Check indexing progress','Follow the job for your folder and see what stopped it.','Find the job','Open Jobs and logs and choose the folder.','Read the last event','If the job failed, open its details and follow the available recovery action.','Open Jobs and logs','jobs'],
  records: ['Review saved records','Choose which work is saved and how long it is kept.','Choose the project','Open Record settings for the workspace you want to change.','Review the change','Check the capture setting, retention and access before saving.','Open Record settings','records'],
  rebuild: ['Rebuild an older index','Rebuild only the folder marked Rebuild required.','Open the affected index','Check the folder name and source paths in Indexes and sources.','Review the rebuild','Confirm the named index, then follow its new job until it is ready to search.','Open Indexes','reindex'],
  service: ['Reconnect to the local service','Check whether AIRK is running on this computer.','Check the service','Open Service and recovery and choose Check again.','Reconnect','If the service is stopped, start it using the offered local action, then reconnect.','Open Service and recovery','service'],
  scope: ['Find a missing folder','Check which folders your workspace actually searched.','Review scope','Open Workspace switching and inspect the selected folders.','Check indexing','If the folder belongs to the workspace, open Indexes to see whether indexing has finished.','Open Workspace switching','workspace']
};
function guideLink(key) { return url('help-article') + '&guide=' + key; }
for (const item of screen.querySelectorAll('[data-guide]')) item.href = guideLink(item.dataset.guide);
if (area === 'Help') {
  for (const [i,key] of ['index','passage','connect'].entries()) nav.querySelectorAll('section')[1].querySelectorAll('a')[i].href = guideLink(key);
}
const guide = guides[params.get('guide')];
if (active === 'help-article' && guide) {
  const [heading, intro, stepOne, first, stepTwo, second, actionName, destination] = guide;
  screen.querySelector('h1').textContent = heading;
  screen.querySelector('.lead').textContent = intro;
  const list = screen.querySelector('.steps');
  list.replaceChildren();
  for (const [name, body] of [[stepOne,first],[stepTwo,second]]) {
    const li = document.createElement('li'), title = document.createElement('h3'), text = document.createElement('p');
    title.textContent = name;
    text.textContent = body;
    li.append(title,text);
    list.append(li);
  }
  const action = screen.querySelector('.article button');
  action.textContent = actionName + ' →';
  action.dataset.go = destination;
  document.querySelector('#breadcrumb b').textContent = heading;
  document.title = heading + ' · AIRK Help';
}
for (const el of document.querySelectorAll('[data-go]')) {
  if (el.tagName === 'A') el.href = url(el.dataset.go);
  else el.onclick = () => {location.href = url(el.dataset.go);};
}
document.body.dataset.screen = active;
