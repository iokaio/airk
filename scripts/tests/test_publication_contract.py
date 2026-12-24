# SPDX-License-Identifier: Apache-2.0
"""Versioned publication contracts over independent complete retained documents."""
import copy
import importlib.util
import json
from pathlib import Path
import unittest

ROOT=Path(__file__).resolve().parents[2]
SPEC=importlib.util.spec_from_file_location('publication',ROOT/'scripts/publication-contract.py')
PUBLICATION=importlib.util.module_from_spec(SPEC);SPEC.loader.exec_module(PUBLICATION)
CASES=json.loads((ROOT/'fixtures/split/receipts/publication_2.json').read_text(encoding='utf-8'))

class PublicationTests(unittest.TestCase):
    def test_independent_full_documents_and_refusals(self):
        self.assertEqual(CASES['schema'],'airk.publication-cases/2')
        self.assertEqual(len(CASES['cases']),40)
        accepted=0
        for row in CASES['cases']:
            before=copy.deepcopy(row['input'])
            with self.subTest(name=row['name'],kind=row['kind']):
                if row['accepted']:
                    accepted+=1
                    self.assertEqual(getattr(PUBLICATION,'validate_'+row['kind'])(row['input']),
                                     'airk-release-catalog/2' if row['kind']=='catalog' else 'airk-github-release/2')
                else:
                    with self.assertRaises(ValueError):getattr(PUBLICATION,'validate_'+row['kind'])(row['input'])
                self.assertEqual(row['input'],before)
        self.assertEqual(accepted,4)
    def test_both_catalog_fixtures_name_the_same_twelve_packages(self):
        shared=json.loads((ROOT/'fixtures/split/receipts/release_catalog.json').read_text(encoding='utf-8'))['base']
        current=CASES['cases'][0]['input']
        self.assertEqual(PUBLICATION.legacy.validate_release_catalog(shared),'airk-release-catalog/1')
        self.assertEqual(shared['assets'],current['assets'])
        _,inputs,assets=PUBLICATION.catalog_names('1.10.0','stable',current['commit'],current['producer'],current['release'])
        self.assertEqual(inputs,set(current['release_inputs']))
        self.assertEqual(assets,set(current['assets']))
        self.assertEqual(len(assets),32);self.assertEqual(len(inputs),20)
        packages={name for name in assets if name.endswith(('.vsix','-portable.zip')) or '-installer.' in name and not name.endswith('.json')}
        self.assertEqual(len(packages),12)
        self.assertEqual(PUBLICATION.standalone.packages('1.10.0'),packages)
        for channel in ('stable','preview'):
            self.assertEqual(PUBLICATION.release_assets('1.10.0',channel),assets)
            for old in ('1.8.24','1.9.0','1.9.200'):
                with self.subTest(version=old,channel=channel),self.assertRaisesRegex(ValueError,'package_version'):
                    PUBLICATION.release_assets(old,channel)

if __name__=='__main__':unittest.main()
