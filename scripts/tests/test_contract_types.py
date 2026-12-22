# SPDX-License-Identifier: Apache-2.0
"""The contract type renderer must render the supported subset and refuse the rest."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("contract_types", ROOT / "scripts" / "dev" / "contract_types.py")
TYPES = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TYPES)


class Render(unittest.TestCase):
    def test_scalars_unions_and_objects(self):
        self.assertEqual(TYPES.render({"type": "string"}), "string")
        self.assertEqual(TYPES.render({"type": "integer", "format": "uint64", "minimum": 0}), "number")
        self.assertEqual(TYPES.render({"type": ["string", "null"]}), "string | null")
        self.assertEqual(TYPES.render({"enum": ["a", "b"]}), '"a" | "b"')
        self.assertEqual(TYPES.render({"type": "string", "const": "hello"}), '"hello"')
        self.assertEqual(TYPES.render({"$ref": "#/$defs/Name"}), "Name")
        self.assertEqual(TYPES.render({"type": "array", "items": {"type": "boolean"}}), "Array<boolean>")
        self.assertEqual(TYPES.render({"description": "opaque"}), "unknown")
        rendered = TYPES.render({"type": "object", "additionalProperties": False,
                                 "properties": {"a": {"type": "string"}, "b": {"type": "integer"}},
                                 "required": ["a"]})
        self.assertIn("a: string;", rendered)
        self.assertIn("b?: number;", rendered)

    def test_unsupported_constructs_fail(self):
        for schema in ({"type": "object", "additionalProperties": True, "properties": {"known": {"type": "string"}}},
                       {"type": "object", "additionalProperties": True, "required": ["known"]},
                       {"type": "object", "additionalProperties": {"type": "string"}, "properties": {"known": {"type": "string"}}},
                       {"type": "object", "additionalProperties": {"type": "string"}, "required": ["known"]},
                       {"allOf": [{"type": "string"}]},
                       {"$ref": "https://example.invalid/x"},
                       {"type": "tuple"}):
            with self.assertRaises(TYPES.Unsupported, msg=json.dumps(schema)):
                TYPES.render(schema)

    def test_a_tag_beside_a_reference_is_kept(self):
        tagged = {"type": "object", "$ref": "#/$defs/DocumentReply",
                  "properties": {"kind": {"type": "string", "const": "document"}}, "required": ["kind"]}
        self.assertEqual(TYPES.render(tagged), '{\n    kind: "document";\n} & DocumentReply')
        self.assertEqual(TYPES.render({"$ref": "#/$defs/Limits", "default": {}, "description": "x"}), "Limits")
        for beside in ({"enum": ["a"]}, {"type": "object"}, {"properties": {"a": {"type": "string"}}},
                       {**tagged, "additionalProperties": False}):
            with self.assertRaises(TYPES.Unsupported, msg=json.dumps(beside)):
                TYPES.render({"$ref": "#/$defs/Name", **beside})

    def test_native_pure_json_maps_and_literal_task_keys_keep_exact_types(self):
        self.assertEqual(TYPES.render({"type": "object", "additionalProperties": True}), "Record<string, unknown>")
        key = "airk.context_next_read.v1"
        rendered = TYPES.render({"type": "object", "additionalProperties": False,
            "properties": {key: {"type": "object", "additionalProperties": True}}, "required": [key]})
        self.assertIn('"airk.context_next_read.v1": Record<string, unknown>;', rendered)
        TYPES.declaration_only('export const ARBITER_CONTRACT = 1; export type Policy = ' + rendered + ';', "arbiter")
        hostile = 'x"; console.log("never"); //'
        escaped = TYPES.render({"type": "object", "additionalProperties": False, "properties": {hostile: {"type": "string"}}})
        self.assertIn(json.dumps(hostile) + '?: string;', escaped)
        TYPES.declaration_only('export const I3_CONTRACT = 1; export type Keys = ' + escaped + ';', "i3")

    def test_closed_empty_request_rejects_properties_in_the_generated_type(self):
        rendered = TYPES.render({"type": "object", "additionalProperties": False}, named=True)
        self.assertEqual(rendered, "Record<string, never>")
        TYPES.declaration_only("export const I3_CONTRACT = 1; export type Request = " + rendered + ";", "i3")

    def test_native_typed_map_preserves_value_contract_and_refuses_unsupported_values(self):
        self.assertEqual(TYPES.render({"type": "object", "additionalProperties": {"$ref": "#/$defs/JointAssetBinding"}}),
                         "Record<string, JointAssetBinding>")
        self.assertEqual(TYPES.render({"type": "object", "additionalProperties": {"type": ["integer", "null"]}}),
                         "Record<string, number | null>")
        with self.assertRaises(TYPES.Unsupported):
            TYPES.render({"type": "object", "additionalProperties": {"allOf": [{"type": "string"}]}})

    def test_check_detects_drift_and_write_repairs_it(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            schema = root / "x.schema.json"
            schema.write_text(json.dumps({"title": "fixture", "i2_contract": 1, "roots": ["A"],
                                          "$defs": {"A": {"enum": ["one"]}}}), encoding="utf-8")
            with mock.patch.dict(TYPES.CONTRACTS, {"i2": schema}), mock.patch.object(TYPES, "ROOT", root):
                self.assertEqual(TYPES.main(["i2", "--check"]), 1)
                self.assertEqual(TYPES.main(["i2", "--write"]), 0)
                self.assertEqual(TYPES.main(["i2", "--check"]), 0)
                self.assertIn('export type A = "one";', (root / "x.ts").read_text(encoding="utf-8"))

    def test_each_contract_names_its_own_version_constant(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            schema = root / "i3.schema.json"
            schema.write_text(json.dumps({"title": "fixture", "i3_contract": 1, "roots": ["A"],
                                          "$defs": {"A": {"type": "object", "additionalProperties": False,
                                                          "properties": {"ok": {"const": True}},
                                                          "required": ["ok"]}}}), encoding="utf-8")
            with mock.patch.dict(TYPES.CONTRACTS, {"i3": schema}), mock.patch.object(TYPES, "ROOT", root):
                rendered = TYPES.generate("i3")
        self.assertIn("export const I3_CONTRACT = 1;", rendered)
        self.assertNotIn("I2_CONTRACT", rendered)
        self.assertIn("ok: true;", rendered)
        self.assertEqual(TYPES.CONTRACTS["i3"], ROOT / "packages/contracts-gen/i3.schema.json")

    def test_checked_in_i2_types_match_their_schema(self):
        self.assertEqual(TYPES.main(["i2", "--check"]), 0)

    def test_checked_in_i3_types_match_their_schema(self):
        self.assertEqual(TYPES.main(["i3", "--check"]), 0)

    def test_checked_in_evidence_types_match_their_schema(self):
        self.assertEqual(TYPES.main(["evidence", "--check"]), 0)
        document = json.loads(TYPES.CONTRACTS["evidence"].read_text(encoding="utf-8"))
        self.assertEqual(document["roots"], ["EvidenceReadRequest", "EvidenceReadReply", "EvidenceReadError",
                                             "LocationTreeRequest", "LocationTreeReply"])
        self.assertLessEqual(set(document["roots"]), set(document["$defs"]))
        operations = [arm["properties"]["op"]["const"] for arm in document["$defs"]["EvidenceOperation"]["oneOf"]]
        results = [arm["properties"]["op"]["const"] for arm in document["$defs"]["EvidenceResult"]["oneOf"]]
        self.assertEqual(operations, ["search", "read", "overview", "map", "verify"])
        self.assertEqual(results, operations)
        rendered = TYPES.generate("evidence")
        self.assertIn('    kind: "document";\n} & DocumentReply | {', rendered)
        self.assertIn('    kind: "outline";', rendered)
        self.assertIn("    section: ProfileFocus;", rendered)

    def test_editor_declarations_are_exact_canonical_bytes_and_checked(self):
        contract = "i3"
        with self.subTest(contract=contract), tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            schema = root / "fixture.schema.json"
            schema.write_text(json.dumps({"title": "fixture", contract + "_contract": 1,
                "$defs": {
                    "A": {"type": "array", "items": {"type": ["string", "null"]}},
                    "SkillClient": {"type": "string", "enum": ["fixture-client", "other-client"]},
                },
                "skill_name_pattern": "^[a-z]{1,12}$",
                "browser_pages": [
                    {"page": "workbench", "path": "/admin/workbench"},
                    {"page": "help", "path": "/admin/help"},
                ]}), encoding="utf-8")
            with mock.patch.dict(TYPES.CONTRACTS, {contract: schema}), mock.patch.object(TYPES, "ROOT", root):
                self.assertEqual(TYPES.main([contract, "--write"]), 0)
                canonical = root / "fixture.ts"
                alias = root / f"packages/vscode/src/generated/{contract}.d.ts"
                self.assertEqual(alias.read_bytes(), canonical.read_bytes())
                self.assertEqual(TYPES.main([contract, "--check"]), 0)
                runtime = root / "i3.routes.ts"
                prefix = "export const BROWSER_PAGES = "
                source = runtime.read_text(encoding="utf-8")
                self.assertIn("Do not edit.", source)
                payload = source.split(prefix, 1)[1].removesuffix(" as const;\n")
                self.assertEqual(json.loads(payload), [
                    {"page": "workbench", "path": "/admin/workbench"},
                    {"page": "help", "path": "/admin/help"},
                ])
                self.assertNotIn(prefix, alias.read_text(encoding="utf-8"))
                names = alias.with_name("skillName.ts")
                generated = names.read_text(encoding="utf-8")
                self.assertIn('export const SKILL_NAME_PATTERN = "^[a-z]{1,12}$";', generated)
                clients = generated.split("export const SKILL_CLIENTS = ", 1)[1]
                self.assertEqual(json.loads(clients.removesuffix(" as const satisfies readonly SkillClient[];\n")),
                                 ["fixture-client", "other-client"])
                for old, new in (("{1,12}", "{1,13}"), ("fixture-client", "unexpected-client")):
                    names.write_text(generated.replace(old, new), encoding="utf-8")
                    self.assertEqual(TYPES.main([contract, "--check"]), 1)
                    self.assertEqual(TYPES.main([contract, "--write"]), 0)
                    self.assertEqual(TYPES.main([contract, "--check"]), 0)
                runtime.write_text(source.replace('"help"', '"unknown"'), encoding="utf-8")
                self.assertEqual(TYPES.main([contract, "--check"]), 1)
                self.assertEqual(TYPES.main([contract, "--write"]), 0)
                self.assertEqual(TYPES.main([contract, "--check"]), 0)
                alias.write_bytes(alias.read_bytes() + b"\n")
                self.assertEqual(TYPES.main([contract, "--check"]), 1)
                alias.unlink()
                self.assertEqual(TYPES.main([contract, "--check"]), 1)

    def test_i3_without_route_roster_refuses_generation(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            schema = root / "i3.schema.json"
            schema.write_text('{"title":"fixture","i3_contract":1,"$defs":{}}', encoding="utf-8")
            with mock.patch.dict(TYPES.CONTRACTS, {"i3": schema}), mock.patch.object(TYPES, "ROOT", root):
                with mock.patch("sys.stderr") as stderr:
                    self.assertEqual(TYPES.main(["i3", "--write"]), 1)
                self.assertIn("requires a nonempty browser_pages list",
                              "".join(call.args[0] for call in stderr.write.call_args_list))
                self.assertFalse((root / "i3.routes.ts").exists())

    def test_declaration_guard_refuses_runtime_even_inside_documentation_escape(self):
        valid = '/* doc */ export const I3_CONTRACT = 1; export type A = { x?: Array<string | null>; };'
        TYPES.declaration_only(valid, "i3")
        for suffix in (' export function run() {}', ' export const evil = 2;',
                       ' console.log("run");', ' export type B = typeof run();'):
            with self.subTest(suffix=suffix), self.assertRaises(TYPES.Unsupported):
                TYPES.declaration_only(valid + suffix, "i3")
        with self.assertRaises(TYPES.Unsupported):
            TYPES.declaration_only('export const I3_CONTRACT = 1; /** */ console.log("run"); /* */', "i3")


if __name__ == "__main__":
    unittest.main()
