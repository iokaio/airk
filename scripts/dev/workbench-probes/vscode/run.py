# SPDX-License-Identifier: Apache-2.0
"""Run the VS Code-native Workbench search slice against an isolated debug pair."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import uuid

ROOT = Path(__file__).resolve().parents[4]


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    loaded = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(loaded)
    return loaded


def sha256(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def execute(command, *, input=None, timeout=120, check=True, env=None):
    result = subprocess.run(command, cwd=ROOT, input=input, capture_output=True, text=True, encoding='utf-8',
                            timeout=timeout, env=env, creationflags=subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0)
    if check and result.returncode:
        raise RuntimeError(f"Command failed ({result.returncode}): {command}\n{result.stderr[-4096:]}\n{result.stdout[-4096:]}")
    return result


def start_admitted_service(airk, airkctl, run, environment):
    owner_base = run / 'native-owner-base'
    seed_log = open(run / 'owner-root-seed.log', 'wb')
    seed = subprocess.Popen([str(airk), '__airk_role', 'service-foreground', '--runtime-dir', str(owner_base)],
                            cwd=ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=seed_log,
                            env=environment, creationflags=subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0)
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        health = execute([str(airkctl), 'service', 'health', '--runtime-dir', str(owner_base), '--output', 'json'],
                         check=False, timeout=10, env=environment)
        if health.returncode == 0: break
        if seed.poll() is not None: raise RuntimeError(f'Owner-root seed exited {seed.returncode}')
        time.sleep(.05)
    else: raise RuntimeError('Owner-root seed did not become healthy')
    execute([str(airkctl), 'service', 'shutdown', '--runtime-dir', str(owner_base), '--output', 'json'],
            check=False, timeout=45, env=environment)
    seed.wait(timeout=45); seed_log.close()
    control = owner_base / 'control'
    request_dir = control / 'start'
    request_dir.mkdir(parents=True)
    nonce = uuid.uuid4().hex; now = int(time.time() * 1000)
    request = {'schema': 'airk-start-request/1', 'nonce': nonce, 'mode': 'explicit',
               'created_unix_ms': now, 'expires_unix_ms': now + 20_000}
    (request_dir / f'{nonce}.json').write_bytes((json.dumps(request, separators=(',', ':')) + '\n').encode('utf-8'))
    log = open(run / 'airk-service.log', 'wb')
    child = subprocess.Popen([str(airk), '__airk_role', 'service-detached', '--runtime-dir', str(control),
                              '--start-request', nonce], cwd=ROOT, stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=log, env=environment,
                             creationflags=subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0)
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        if child.poll() is not None:
            log.flush(); raise RuntimeError(f'Owned admitted AIRK service exited {child.returncode}')
        health = execute([str(airkctl), 'service', 'health', '--runtime-dir', str(control), '--output', 'json'],
                         check=False, timeout=10, env=environment)
        if health.returncode == 0:
            return child, log, control, json.loads(health.stdout)
        time.sleep(.05)
    raise RuntimeError('Owned admitted AIRK service did not become healthy')

def rpc(airkctl, control, request, environment):
    result = execute([str(airkctl), 'service', 'rpc', '--runtime-dir', str(control), '--stdin'],
                     input=json.dumps(request), timeout=120, env=environment)
    return json.loads(result.stdout)


def wait_job(read, receipt):
    deadline = time.monotonic() + 180
    while time.monotonic() < deadline:
        job = read({'job': {'id': receipt['job']['id']}})['job']
        if job['state'] in ('succeeded', 'failed', 'canceled'):
            if job['state'] != 'succeeded':
                raise RuntimeError(f'Index job did not succeed: {job}')
            return job
        time.sleep(.05)
    raise RuntimeError('Index job did not settle')


def index_root(airkctl, control, source, data, collection, registration, environment):
    result = execute([str(airkctl), '--output', 'json', '--service-runtime-dir', str(control),
                     '--service-project', registration['binding'], '--root', str(source),
                     '--data-dir', str(data), '--collection', collection, 'index'], timeout=180, env=environment)
    return wait_job(lambda value: rpc(airkctl, control, value, environment), json.loads(result.stdout))


def editor_test(root, editor, run, airkctl, control, indexes, report, environment):
    driver = run / 'driver'
    profile = run / 'editor-profile'
    extensions = run / 'editor-extensions'
    workspace = run / 'workspace'
    for directory in (driver, profile, extensions):
        directory.mkdir(parents=True, exist_ok=True)
    (profile / 'User').mkdir(exist_ok=True)
    (profile / 'User' / 'settings.json').write_text(json.dumps({
        'security.workspace.trust.enabled': False, 'extensions.autoCheckUpdates': False,
        'extensions.autoUpdate': False, 'update.mode': 'none', 'workbench.startupEditor': 'none'}), encoding='utf-8')
    (driver / 'package.json').write_text(json.dumps({
        'name': 'airk-workbench-vscode-probe', 'displayName': 'AIRK Workbench VS Code probe',
        'publisher': 'local-test', 'version': '0.0.1', 'engines': {'vscode': '^1.140.0'},
        'main': './extension.js'}), encoding='utf-8')
    (driver / 'extension.js').write_text('exports.activate=()=>{};\n', encoding='utf-8')
    (driver / 'fake-client.cjs').write_text(
        "const crypto=require('node:crypto');let chunks=[];"
        "process.stdin.on('data',chunk=>chunks.push(chunk));"
        "process.stdin.on('end',()=>{const bytes=Buffer.concat(chunks);"
        "process.stdout.write(JSON.stringify({bytes:bytes.length,sha256:crypto.createHash('sha256').update(bytes).digest('hex')}));});\n",
        encoding='utf-8')
    result_file = run / 'editor-result.json'
    native_claim = json.loads((ROOT / 'fixtures/split/i2/workbench_lifecycle/native-admission-claim.json')
                              .read_text(encoding='utf-8'))['transfers'][0]['claim']
    packet = native_claim['packet']
    native_result = {'schema': 'airk.workbench.turn-result/1', 'outcome': {'status': 'ready', 'request': packet,
        'receipt': {'packet_id': packet['packet_id'], 'draft_revision': '00000000000000000000000000000058',
                    'destination': packet['destination'], 'packet_sha256': packet['packet_sha256'],
                    'attachment_bytes': len(packet['attachment_utf8'].encode('utf-8')),
                    'attachment_budget_bytes': packet['attachment_budget_bytes'],
                    'context_enabled': packet['context_enabled'],
                    'included_item_ids': ['00000000000000000000000000000001'], 'omissions': []}}}
    request = {'airkctl': str(airkctl.resolve()), 'airkctl_sha256': sha256(airkctl), 'control': str(control.resolve()),
               'indexes': indexes, 'native_result': native_result, 'binding': native_claim['binding'],
               'fake_client': str((driver / 'fake-client.cjs').resolve()), 'report': str(result_file.resolve())}
    request_file = run / 'request.json'
    request_file.write_text(json.dumps(request, indent=2) + '\n', encoding='utf-8')
    test = f'''const fs=require('node:fs/promises'),crypto=require('node:crypto'),path=require('node:path');
const {{AirkctlSession}}=require({json.dumps(str(root / 'packages/vscode/out/airkctl/session.js'))});
const {{WorkbenchSearchPanel}}=require({json.dumps(str(root / 'packages/vscode/out/workbench/panel.js'))});
exports.run=async()=>{{
 const request=JSON.parse(await fs.readFile({json.dumps(str(request_file))},'utf8'));
 const bytes=await fs.readFile(request.airkctl),actual=crypto.createHash('sha256').update(bytes).digest('hex');
 if(actual!==request.airkctl_sha256)throw Error('airkctl identity changed');
 const {{spawn}}=require('node:child_process');
 const session=new AirkctlSession({{clientVersion:'1.8.213',label:'Workbench VS Code integrated probe',launch:(image,label)=>spawn(image.path,['--service-runtime-dir',request.control,'session','--owner-watch',...(label?['--label',label]:[])],{{cwd:path.dirname(image.path),env:process.env,windowsHide:true,stdio:'pipe'}})}});
 session.bind({{path:request.airkctl,sha256:actual,version:'1.8.213'}});
 const vscodeHost={{windowScope:{{loadChoices:async()=>{{}},readIndexSets:async()=>{{}},searchScopeChoices:()=>({{indexes:request.indexes.map(row=>({{id:row.id,name:row.name,tombstone:false,backing:{{root:row.root}}}})),indexSets:Object.fromEntries(request.indexes.map(row=>[row.id,row.projects]))}})}}}};
 const client={{id:request.binding.adapter_id,label:'Claude Code fake',version:request.binding.adapter_version,executable:request.binding.executable,workingDirectory:request.binding.working_directory,destination:request.binding.destination,billingMode:'unknown',editModes:['automatic','ask_before_editing','read_only'],supportsResume:false,capabilitiesVerified:true,permissionRelay:true}};
 let starts=0;
 const native={{clients:async()=>[client],prepare:async draft=>{{
  const source=draft.items[0];if(draft.prompt!=='Use the selected evidence.'||!source||source.origin.index_id!==request.indexes[0].id||draft.client?.id!==client.id)
    throw Error('fixture seam draft differs from the independent expected draft');
  return request.native_result;
 }},send:async(preview)=>{{
  starts++;const child=spawn(process.execPath,[request.fake_client],{{env:{{...process.env,ELECTRON_RUN_AS_NODE:'1'}},stdio:['pipe','pipe','pipe']}});
  child.stdin.end(preview.request.attachment_utf8);let stdout='';child.stdout.on('data',bytes=>stdout+=bytes);const code=await new Promise((resolve,reject)=>{{child.once('error',reject);child.once('exit',resolve);}});
  if(code!==0)throw Error('fake client exit '+code);const observed=JSON.parse(stdout);if(observed.sha256!==preview.request.packet_sha256||observed.bytes!==Buffer.byteLength(preview.request.attachment_utf8))throw Error('fake client received changed bytes');
  return {{receipt:{{adapter_id:client.id,adapter_version:client.version,allow_subagents:false,child_limit:0,click_id:'30000000000000000000000000000001',conversation_id:'20000000000000000000000000000001',destination:client.destination,effective_edit_mode:'automatic',executable:client.executable,history:{{kind:'fresh'}},intended_write_folder:client.workingDirectory,owner_id:'10000000000000000000000000000001',packet_id:preview.request.packet_id,packet_sha256:preview.request.packet_sha256,process_owner_id:'40000000000000000000000000000001',read_scope_id:preview.request.read_scope_id,turn_kind:'work'}},phase:'terminal',stop_status:'stopped',terminal_kind:'completed',uncertain_reason:null,vendor_session_id:'fake-session',vendor_turn_id:'fake-turn'}};
 }},stop:async turn=>turn}};
 const panel=new WorkbenchSearchPanel({{extensionUri:require('vscode').Uri.file({json.dumps(str(root / 'packages/vscode'))})}},{{session,host:vscodeHost,output:{{appendLine:()=>{{}}}},native}});
 try{{await panel.open('settlement date');const source=panel.snapshot().results[0];await panel.contextResult(source.id,false);await panel.receive({{type:'composer.prompt',text:'Use the selected evidence.'}});await panel.receive({{type:'composer.preview'}});const preview=panel.snapshot().composer.preview;if(starts!==0||!preview?.request)throw Error('non-Send action crossed the agent fence');const draftHash=crypto.createHash('sha256').update(JSON.stringify({{prompt:panel.snapshot().composer.prompt,source:source.origin}})).digest('hex');await panel.receive({{type:'composer.send'}});const state=panel.snapshot();state.fixture_seam_only=true;state.fake_client_starts=starts;state.preview_receipt_bytes=preview.receipt.attachment_bytes;state.preview_attachment_bytes=Buffer.byteLength(preview.request.attachment_utf8);state.expected_draft_sha256=draftHash;state.expected_packet_sha256=preview.request.packet_sha256;await fs.writeFile(request.report,JSON.stringify(state,null,2)+'\\n');}}
 finally{{panel.dispose();session.dispose();}}
}};'''
    (driver / 'test.js').write_text(test, encoding='utf-8')
    log = open(run / 'editor.log', 'wb')
    args = [str(editor), str(workspace), '--new-window', '--user-data-dir', str(profile), '--extensions-dir', str(extensions),
            '--shared-data-dir', str(run / 'editor-shared'), '--extensionDevelopmentPath=' + str(driver),
            '--extensionTestsPath=' + str(driver / 'test.js'), '--skip-welcome', '--skip-release-notes',
            '--disable-updates', '--disable-telemetry', '--disable-gpu']
    process = subprocess.Popen(args, cwd=ROOT,
                               stdout=log, stderr=log, env=environment,
                               creationflags=subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0)
    try:
        process.wait(timeout=180)
    except subprocess.TimeoutExpired:
        process.kill(); process.wait(timeout=15)
        raise RuntimeError('Owned VS Code process timed out')
    finally:
        log.close()
    if process.returncode != 0:
        raise RuntimeError(f'Owned VS Code process exited {process.returncode}; see editor.log')
    state = json.loads(result_file.read_text(encoding='utf-8'))
    state['editor_process'] = {'pid': process.pid, 'exit_code': process.returncode}
    report.write_text(json.dumps(state, indent=2) + '\n', encoding='utf-8')
    return state


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--editor', type=Path, required=True)
    parser.add_argument('--airk', type=Path, required=True)
    parser.add_argument('--airkctl', type=Path, required=True)
    parser.add_argument('--run-root', type=Path, required=True)
    parser.add_argument('--report', type=Path, required=True)
    args = parser.parse_args()
    run = args.run_root.resolve()
    if run.exists():
        parser.error('Select a fresh --run-root; retained evidence is never overwritten')
    run.mkdir(parents=True)
    started = time.monotonic()
    airk, airkctl = args.airk.resolve(strict=True), args.airkctl.resolve(strict=True)
    fixture = ROOT / 'fixtures/workbench-v2/workspace'
    workspace = run / 'workspace'
    workspace.mkdir()
    sources, data = {}, run / 'data'
    data.mkdir()
    for name in ('exporter', 'importer', 'payments'):
        destination = workspace / name
        shutil.copytree(fixture / name, destination)
        sources[name] = destination
    client_home = run / 'client-home'
    client_home.mkdir()
    environment = {**os.environ, 'HOME': str(client_home), 'USERPROFILE': str(client_home),
                   'APPDATA': str(client_home / 'AppData' / 'Roaming'),
                   'LOCALAPPDATA': str(client_home / 'AppData' / 'Local'),
                   'XDG_CONFIG_HOME': str(client_home / '.config'), 'XDG_DATA_HOME': str(client_home / '.local' / 'share'),
                   'XDG_STATE_HOME': str(client_home / '.local' / 'state'), 'XDG_CACHE_HOME': str(client_home / '.cache')}
    observations = {}
    child = log = control = None
    try:
        child, log, control, health = start_admitted_service(airk, airkctl, run, environment)
        setup = module('workbench_vscode_setup', ROOT / 'scripts/check-runtime-upgrade.py')
        read = lambda request: rpc(airkctl, control, request, environment)
        indexes = []
        for name in ('exporter', 'importer'):
            registration, selection = setup.reviewed_fixture(read, sources[name], data / name, collection=name, persistent_grant=False)
            observations[name] = {'registration': registration, 'selection': selection,
                                  'job': index_root(airkctl, control, sources[name], data / name, name, registration, environment)}
            indexes.append({'id': selection['index_id'], 'projects': selection['project_ids'], 'name': name, 'root': str(sources[name])})
        state = editor_test(ROOT, args.editor.resolve(strict=True), run, airkctl, control, indexes, args.report.resolve(), environment)
        # Expectations come from fixtures/workbench-v2/{README,developer/steps}.md, not from the mapper.
        relatives = {row['relative'] for row in state['results']}
        if not any(value in relatives for value in ('src/csv.rs', 'docs/export.md')):
            raise AssertionError(f'Exporter settlement-date evidence missing: {relatives}')
        if state['query'] != 'settlement date':
            raise AssertionError('Editor selection query was not retained')
        missing = {row['name'] for row in state['missing']}
        if 'payments' not in missing:
            raise AssertionError(f'Unindexed Payments fixture was not shown: {missing}')
        if len(state['coverage']) != 2 or any(row['coverage'] != 'complete' for row in state['coverage']):
            raise AssertionError(f'Indexed-root coverage differed: {state["coverage"]}')
        if state.get('fake_client_starts') != 1:
            raise AssertionError(f'Only Send should start the fake client: {state.get("fake_client_starts")}')
        if state.get('preview_attachment_bytes') != state.get('preview_receipt_bytes'):
            raise AssertionError('Native preview bytes differ from the preparation receipt')
        if state.get('composer', {}).get('turn', {}).get('terminal_kind') != 'completed':
            raise AssertionError('Fake-client Send did not produce a terminal turn')
        receipt = {'schema': 'airk.workbench-vscode-probe/1', 'status': 'passed', 'scope': 'fixture_seam_only',
                   'base': 'cb55b951e517273d2075b733ebafc42ded3acc3f',
                   'elapsed_ms': round((time.monotonic() - started) * 1000), 'health': health,
                   'service_pid': child.pid, 'indexes': indexes, 'observations': observations,
                   'fixture_hashes': {str(path): sha256(path) for source in sources.values() for path in source.rglob('*') if path.is_file()},
                   'webview': state}
        args.report.resolve().write_text(json.dumps(receipt, indent=2) + '\n', encoding='utf-8')
        print(json.dumps({'tests': 1, 'passed': 1, 'report': str(args.report.resolve())}))
    finally:
        if child and child.poll() is None:
            execute([str(airkctl), 'service', 'shutdown', '--runtime-dir', str(control), '--output', 'json'], check=False, timeout=45, env=environment)
            try: child.wait(timeout=45)
            except subprocess.TimeoutExpired:
                child.kill(); child.wait(timeout=15); raise RuntimeError('Owned AIRK service did not stop')
        if log: log.close()

if __name__ == '__main__':
    main()