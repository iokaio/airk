# SPDX-License-Identifier: Apache-2.0
"""Versioned Python publication contracts; no network, files, signing or execution.

split_receipts owns the package roster and the shared catalog checks. This module owns the
published release record, its catalog identity and the listing media. Live producer/run and
platform signature qualification remain consumer duties.
"""
import importlib.util
import json
from pathlib import Path
import re


def _load(name):
    spec=importlib.util.spec_from_file_location('publication_'+name.replace('-','_'),Path(__file__).with_name(name+'.py'))
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module);return module

legacy=_load('split_receipts')
standalone=legacy.standalone
CATALOG='airk-release-catalog/2'
RELEASE='airk-github-release/2'
SHA=re.compile(r'[0-9a-f]{64}')
GIT=re.compile(r'[0-9a-f]{40}')
POSITIVE=re.compile(r'[1-9][0-9]*')
# Product screenshots published beside release.json from 1.9.0. They are listing
# media for the downloads page and the Marketplace README, not packages, so
# release.json's asset inventory and digests stay unchanged; SHA256SUMS covers them.
SCREENSHOTS={
    'airk-workbench-vscode.png': (
        'Workbench in VS Code', 'Search and read cited evidence beside your code.',
        'AIRK Workbench in VS Code showing cited search results and a Python passage'),
    'airk-workbench-web.png': (
        'Workbench in the browser', 'Find passages in your folders and read them in place.',
        'AIRK Workbench in the browser showing ranked results and a cited Python passage'),
    'airk-admin-web.png': (
        'Admin in the browser', 'Manage the folders you approved and see whether their indexes are ready.',
        'AIRK Admin in the browser showing three indexed folders of a fictional payout project'),
}
LEGACY_ADMIN_SCREEN='airk-admin-vscode.png'
CURRENT_SCREENSHOT_VERSION=(1,10,0)
SCREENSHOT_VERSION=(1,9,0)
RECORD_FILES=('release.json','release-notes.md','SHA256SUMS')
# From 1.9.0 the Marketplace README and the GitHub release notes show the
# owner-approved screens archived in docs/design/screens, served from main
# (owner decision, 12 December 2026). Workbench in VS Code, Workbench in the
# browser, the Workbench console, Management in VS Code and Admin.
LISTING_BASE='https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/'
LEGACY_LISTING_SCREENS=(
    'host/w08-outgoing-evidence-human-readable-covering-tests-and-exact-attachment-disclosure/dark-wide.png',
    'workbench/005-search-scored-matches-and-inspected-passage/dark-wide.png',
    'host/c07-search-indexed-passages-and-pagination/dark-120-columns.png',
    'management/008-indexes-and-sources-index-list/dark-wide.png',
    'admin/001-overview-service-running-and-named-index-observations/dark-wide.png',
)


LISTING_SCREENS=tuple('release-1.10/'+name for name in SCREENSHOTS)


def screenshot_rows(version):
    """Product and description used on a source preview or for the requested release."""
    if version is None or tuple(map(int,version.split('.')))>=CURRENT_SCREENSHOT_VERSION:
        return SCREENSHOTS
    return {**SCREENSHOTS, LEGACY_ADMIN_SCREEN: (
        'Admin in VS Code', 'The same Admin in an editor tab.',
        'AIRK Admin in VS Code with one fictional indexed folder')}


def listing_screens(version):
    standalone.required(version,'stable')  # Validate the version grammar.
    parts=tuple(map(int,version.split('.')))
    if parts>=CURRENT_SCREENSHOT_VERSION:
        return LISTING_SCREENS
    return LEGACY_LISTING_SCREENS if parts>=SCREENSHOT_VERSION else ()


def listing_screen_urls(version):
    return [LISTING_BASE+path for path in listing_screens(version)]


def current(version,channel):
    """Whether this release uses the twelve-package set; no other set is published."""
    return standalone.required(version,channel)


def screenshot_assets(version):
    standalone.required(version,'stable')  # Validate the version grammar.
    return set(screenshot_rows(version)) if tuple(map(int,version.split('.')))>=SCREENSHOT_VERSION else set()


def record_files(version):
    """Published files beside the release.json asset inventory."""
    return set(RECORD_FILES)|screenshot_assets(version)


release_assets=legacy.release_assets
catalog_names=legacy.catalog_names
release_inputs=legacy.release_inputs


def installer_rows(version,channel):
    return {target:{'artifact':standalone.artifact(version,target),'manifest':standalone.manifest(version,target),
                    'headless':standalone.headless()} for target in standalone.TARGETS}


def validate_catalog(document):
    if not isinstance(document,dict) or document.get('schema')!=CATALOG:
        raise ValueError('Publication catalog schema differs')
    legacy.validate_release_catalog({**document,'schema':legacy.RELEASE_CATALOG})
    return CATALOG


def validate_release(document):
    fields={'schema','tag','package_version','commit','tree','channel','run_id','attempt','assets','producer','installers'}
    if not isinstance(document,dict) or set(document)!=fields or document.get('schema')!=RELEASE:
        raise ValueError('Publication release schema or fields differ')
    version,channel=document['package_version'],document['channel']
    if not isinstance(version,str) or not current(version,channel):
        raise ValueError('Release version predates the current package set')
    if not re.fullmatch(r'v'+re.escape(version)+(r'(?:-build\.[1-9][0-9]*)?' if channel=='preview' else ''),str(document['tag'])):
        raise ValueError('Publication release tag differs')
    for key in ('commit','tree'):
        if not isinstance(document[key],str) or not GIT.fullmatch(document[key]):
            raise ValueError('Publication source identity differs')
    for key in ('run_id','attempt'):
        if not isinstance(document[key],str) or not POSITIVE.fullmatch(document[key]):
            raise ValueError('Publication run identity differs')
    assets=document['assets']
    if (not isinstance(assets,dict) or set(assets)!=release_assets(version,channel)
            or any(not isinstance(value,str) or not SHA.fullmatch(value) for value in assets.values())):
        raise ValueError('Publication asset inventory or digest differs')
    if json.dumps(document['installers'],sort_keys=True,separators=(',',':')) != json.dumps(installer_rows(version,channel),sort_keys=True,separators=(',',':')):
        raise ValueError('Official installer capability or selection differs')
    producer=document['producer']
    if not isinstance(producer,dict) or producer.get('commit')!=document['commit']:
        raise ValueError('Publication producer source differs')
    return RELEASE
