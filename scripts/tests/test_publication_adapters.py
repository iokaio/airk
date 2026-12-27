# SPDX-License-Identifier: Apache-2.0
"""Publication adapters consume the reviewed /2 policy; no native binaries execute."""
import copy
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

ROOT=Path(__file__).resolve().parents[2]

def load(name):
    spec=importlib.util.spec_from_file_location('adapter_'+name.replace('-','_'),ROOT/'scripts'/f'{name}.py')
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module);return module

CANDIDATES=load('ci-candidates');SITE=load('build-downloads')
CASES=json.loads((ROOT/'fixtures/split/receipts/publication_2.json').read_text(encoding='utf-8'))
RELEASE=next(row['input'] for row in CASES['cases'] if row['name']=='complete stable release')
CATALOG=next(row['input'] for row in CASES['cases'] if row['name']=='complete stable catalog')

class PublicationAdapters(unittest.TestCase):
    def test_assembly_stops_when_any_package_of_any_target_is_missing(self):
        commit=CATALOG['commit'];expected=set(CATALOG['release_inputs'])
        artifacts=[{'id':number+1,'name':name,'expired':False,'digest':'sha256:'+'a'*64,
                    'workflow_run':{'id':2002,'head_sha':commit,'head_branch':'main'}} for number,name in enumerate(sorted(expected))]
        run={'id':2002,'run_attempt':1,'head_sha':commit,'head_branch':'main','event':'workflow_dispatch',
             'path':'.github/workflows/github-release.yml','repository':{'full_name':'iokaio/airk'},
             'head_repository':{'full_name':'iokaio/airk'}}
        self.assertEqual(len(expected),20)
        for missing in sorted(expected):
            with tempfile.TemporaryDirectory() as temporary,patch.object(CANDIDATES,'api',return_value=run),patch.object(CANDIDATES,'run_artifacts',return_value=[a for a in artifacts if a['name']!=missing]),patch.object(CANDIDATES,'download') as download:
                output=Path(temporary)/'download'
                with self.subTest(missing=missing),self.assertRaisesRegex(ValueError,'exactly 20 unique'):
                    CANDIDATES.release_inputs(commit,'2002',output,version='1.10.0')
                self.assertFalse(output.exists());download.assert_not_called()
    def test_complete_same_run_input_selection_downloads_exactly_twenty_bound_artifacts(self):
        commit=CATALOG['commit'];expected=set(CATALOG['release_inputs'])
        artifacts=[{'id':number+1,'name':name,'expired':False,'digest':'sha256:'+'a'*64,
                    'workflow_run':{'id':2002,'head_sha':commit,'head_branch':'main'}} for number,name in enumerate(sorted(expected))]
        run={'id':2002,'run_attempt':1,'head_sha':commit,'head_branch':'main','event':'workflow_dispatch',
             'path':'.github/workflows/github-release.yml','repository':{'full_name':'iokaio/airk'},'head_repository':{'full_name':'iokaio/airk'}}
        def download(_artifact,destination):
            destination.mkdir();(destination/('source.json' if destination.name.startswith('airk-source-') else 'opaque')).write_text('{}')
        with tempfile.TemporaryDirectory() as temporary,patch.object(CANDIDATES,'api',return_value=run),patch.object(CANDIDATES,'run_artifacts',return_value=artifacts),patch.object(CANDIDATES,'download',side_effect=download) as copied:
            output=Path(temporary)/'download';CANDIDATES.release_inputs(commit,'2002',output,version='1.10.0')
            self.assertEqual({path.name for path in output.iterdir()},expected);self.assertEqual(copied.call_count,20)

    def release_metadata(self, document):
        encoded=json.dumps(document).encode();tag=document['tag']
        names=set(document['assets'])|{'release.json','release-notes.md','SHA256SUMS','airk-admin-web.png',
                                       'airk-workbench-web.png','airk-workbench-vscode.png'}
        release={'tag_name':tag,'draft':False,'prerelease':document['channel']=='preview','published_at':'2026-11-14T00:00:00Z',
                 'assets':[{'id':number+1,'name':name,'state':'uploaded','size':len(encoded) if name=='release.json' else 1234,
                            'digest':'sha256:'+(SITE.hashlib.sha256(encoded).hexdigest() if name=='release.json' else document['assets'].get(name,'0'*64)),
                            'browser_download_url':f'{SITE.GITHUB}/releases/download/{tag}/{name}'} for number,name in enumerate(sorted(names))]}
        return release,encoded
    def test_site_offers_three_packages_for_each_platform_apart_from_the_developer_payload(self):
        release,record=self.release_metadata(RELEASE)
        selected=SITE.select_releases([release],lambda _:record)
        html=SITE.render_downloads(selected)
        for label in ('VS Code package','Installer','Portable ZIP'):
            self.assertEqual(html.count(f'<h5>{label}</h5>'),4)
        self.assertEqual(html.count('>Developer native payload for '),4)
        for target,platform,where in (
            ('aarch64-apple-darwin','darwin-arm64','macOS Apple silicon'),
            ('x86_64-apple-darwin','darwin-x64','macOS Intel x64'),
            ('x86_64-pc-windows-msvc','win32-x64','Windows x64'),
            ('x86_64-unknown-linux-gnu','linux-x64','Linux x64'),
        ):
            self.assertEqual(html.count(f'>Developer native payload for {where}</a>'),1)
            for name in (f'{platform}.vsix',f'{platform}.vsix-manifest.json',f'{target}-installer.manifest.json',
                         f'{target}-portable.zip',f'{target}-portable.manifest.json'):
                self.assertIn(f'/airk-1.10.0-{name}"',html)
    def test_malformed_official_installer_capability_is_refused_even_with_matching_record_digest(self):
        record=copy.deepcopy(RELEASE);record['installers']['x86_64-pc-windows-msvc']['headless']['prompts']=0
        release,encoded=self.release_metadata(record)
        with self.assertRaisesRegex(ValueError,'capability'):
            SITE.select_releases([release],lambda _:encoded)

if __name__=='__main__':unittest.main()
