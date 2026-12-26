// SPDX-License-Identifier: Apache-2.0
// The compact list of approved folders and saved groups in the Activity Bar.
import { render, type JSX } from 'preact';
import { useEffect, useLayoutEffect, useState } from 'preact/hooks';
import { ADD_FOLDER, pathOf } from '../../../admin/src/address';
import { Icon, type IconName } from '../../../admin/src/icons';
import { readCatalog, type Folder } from '../../../admin/src/manage/catalog';
import { healthLine, readHealth, type Health } from '../../../admin/src/manage/health';
import { Button, Trouble, useRead } from '../../../admin/src/manage/parts';
import { setPageHost } from '../../../admin/src/pageHost';
import { AppearanceMenu, followTheme } from './appearance';
import { editorPages } from './pages';
import { ServiceStep, useConnection, useWindow } from './parts';
import { act, app, followService, onCommand, ready } from './port';
import './folders.css';

const POLL_MS = 3000;
/** The state beside each folder. Work in progress is read again while the list is loaded. */
function useStates(folders: readonly Folder[] | null, turn: number): ReadonlyMap<string, Health> {
  const [states, setStates] = useState<ReadonlyMap<string, Health>>(new Map()), key = folders?.map(folder => folder.id).join() ?? '';
  useEffect(() => {
    if (!folders?.length) return;
    const ended = new AbortController();
    let timer = 0;
    const read = async (list: readonly Folder[]) => {
      const busy: Folder[] = [];
      for (let at = 0; at < list.length; at += 4) {
        const part = list.slice(at, at + 4), found = await Promise.all(part.map(folder => readHealth(folder, ended.signal)));
        if (ended.signal.aborted) return;
        setStates(now => { const next = new Map(now); part.forEach((folder, index) => next.set(folder.id, found[index]!)); return next; });
        busy.push(...part.filter((_, index) => {
          const state = found[index]!;
          return state.job !== null && (!state.paused || state.job.running || state.job.work === 'applying_exclusion');
        }));
      }
      if (busy.length) timer = window.setTimeout(() => void read(busy), POLL_MS);
    };
    void read(folders);
    return () => { ended.abort(); clearTimeout(timer); };
  }, [key, turn]);
  return states;
}

const openAdmin = (path: string) => act({ kind: 'admin', path });
const addFolder = () => openAdmin(pathOf('folders') + ADD_FOLDER);
function Section({ title, add, children }: { title: string; add: { label: string; run(): void }; children: JSX.Element }): JSX.Element {
  const [open, setOpen] = useState(true), id = title.toLowerCase().replaceAll(' ', '-');
  return <section class="list" aria-labelledby={id}>
    <div class="list-head"><h2 id={id}><button type="button" aria-expanded={open ? 'true' : 'false'} onClick={() => setOpen(now => !now)}><Icon name="chevron" size={14} /><span>{title}</span></button></h2>
      <button type="button" class="button icon" aria-label={add.label} title={add.label} onClick={add.run}><Icon name="plus" size={16} /></button></div>
    {open && children}
  </section>;
}
function Row({ icon, name, title, chosen, choose, children }: { icon: IconName; name: string; title: string; chosen: boolean; choose(): void; children: JSX.Element }): JSX.Element {
  return <li><button type="button" class="row" title={title} aria-current={chosen ? 'true' : undefined} onClick={choose}>
    <Icon name={icon} size={16} /><span class="name">{name}</span>{children}</button></li>;
}

function Lists(): JSX.Element {
  const connection = useConnection(), [turn, setTurn] = useState(0), [chosen, setChosen] = useState('');
  useLayoutEffect(() => onCommand(command => { if (command.type === 'changed' || command.type === 'shown') setTurn(now => now + 1); }), []);
  const catalog = useRead(readCatalog, [connection.turn, turn]), folders = catalog.value?.folders ?? null, states = useStates(folders, connection.turn + turn);
  const open = (name: string) => { setChosen(name); act({ kind: 'workbench', opening: { base: { kind: 'named', name } } }); };
  if (catalog.value === null || folders === null) return catalog.failure ? <Trouble failure={catalog.failure} again={catalog.again} /> : <p class="muted pad" role="status">Reading your folders…</p>;
  const { groups } = catalog.value;
  return <>
    <Trouble failure={catalog.failure} again={catalog.again} />
    <Section title="Indexed folders" add={{ label: 'Add folder', run: addFolder }}>
      {folders.length === 0 ? <div class="pad"><p class="muted">AIRK searches only the folders that you approve.</p><Button look="primary" icon="plus" onClick={addFolder}>Add folder</Button></div>
        : <ul>{folders.map(folder => {
          const state = states.get(folder.id), label = state?.label ?? 'Checking', name = `folder:${folder.name}`;
          return <Row key={folder.id} icon="folder" name={folder.name} title={`${folder.path}\n${label}. ${state ? healthLine(state) : ''}\nOpen in Workbench`} chosen={chosen === name} choose={() => open(name)}>
            <><span class={`dot ${state?.tone ?? 'quiet'}`} aria-hidden="true" /><span class="hidden-text">{label}</span></></Row>;
        })}</ul>}
    </Section>
    <Section title="Saved groups" add={{ label: 'Manage groups', run: () => openAdmin(pathOf('groups')) }}>
      {groups.length === 0 ? <p class="muted pad">A group searches several places at once.</p>
        : <ul>{groups.map(group => {
          const name = `group:${group.name}`;
          return <Row key={group.id} icon="group" name={group.name} title={group.needsReview ? 'A place in this group changed. Review it in Admin.' : 'Open in Workbench'} chosen={chosen === name} choose={() => open(name)}>
            <>{group.needsReview && <span class="count">Needs review</span>}</></Row>;
        })}</ul>}
    </Section>
  </>;
}

function Folders(): JSX.Element {
  const connection = useConnection(), { service } = useWindow();
  return <>
    <AppearanceMenu button={false} />
    <main>{connection.open ? <Lists /> : <ServiceStep compact />}
      <div class="open-links"><Button look="link" icon="group" onClick={() => openAdmin(pathOf('folders'))}>Open Admin</Button>
        <Button look="link" icon="panel" onClick={() => act({ kind: 'workbench', opening: null })}>Open Workbench</Button></div></main>
    <footer class={`service ${service.kind === 'ready' ? '' : 'away'}`} role="status">{service.kind === 'ready' ? 'Service running' : service.kind === 'checking' ? 'Checking the service' : service.starting ? 'Service starting' : 'Service not connected'}</footer>
  </>;
}

followTheme();
setPageHost(editorPages);
followService();
render(<Folders />, app);
ready();
