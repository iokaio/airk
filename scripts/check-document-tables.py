# SPDX-License-Identifier: Apache-2.0
"""Exercise original Office evidence and unsupported PDF handling through the built public CLI."""
import argparse
import contextlib
import hashlib
import importlib.util
import json
from pathlib import Path
import time
import zipfile


spec = importlib.util.spec_from_file_location("airk_service_fixture", Path(__file__).with_name("check-service-clients.py"))
clients = importlib.util.module_from_spec(spec)
spec.loader.exec_module(clients)


def write_package(path, parts):
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="The runtime's airk service image")
    parser.add_argument("--airkctl", type=Path, help="A split pair's own airkctl (verified; derived from the pair when omitted)")
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with clients.owned_client_fixture() as temporary, contextlib.ExitStack() as resources:
        base = Path(temporary).resolve(strict=True)
        root = base / "sources"
        root.mkdir()
        xlsx = root / "requirements.xlsx"
        docx = root / "requirements.docx"
        write_package(xlsx, {
            "xl/workbook.xml": '<workbook xmlns:r="r"><sheets><sheet name="Requirements" r:id="r1"/></sheets></workbook>',
            "xl/_rels/workbook.xml.rels": '<Relationships><Relationship Id="r1" Type="o/worksheet" Target="worksheets/spec.xml"/></Relationships>',
            "xl/worksheets/spec.xml": '<worksheet><sheetData><row r="1"><c t="inlineStr"><is><t>ID</t></is></c><c t="inlineStr"><is><t>Requirement</t></is></c></row><row r="14"><c r="A14" t="inlineStr"><is><t>REQ-9</t></is></c><c r="B14" t="inlineStr"><is><t>The API must respond in at most 200 ms.</t></is></c><c r="C14"><f>1+1</f><v>2</v></c><c r="D14" t="str"><f>""</f><v/></c><c r="E14" t="b"><f>1=1</f></c><c r="F14"><f>2+2</f><v/></c></row><row r="20"><c r="A20" t="inlineStr"><is><t>Merged anchor</t></is></c></row><row r="21"><c r="B21" t="inlineStr"><is><t>Stored continuation</t></is></c></row></sheetData><mergeCells><mergeCell ref="A20:C21"/></mergeCells></worksheet>',
        })
        write_package(docx, {
            "word/document.xml": '<w:document xmlns:w="w"><w:body><w:tbl><w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:p><w:r><w:t>ID</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Requirement</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>REQ-8</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>The cache must hold at least 8 MiB.</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>Ordinary background information.</w:t></w:r></w:p></w:body></w:document>',
        })
        slides = root / "requirements.pptx"
        write_package(slides, {
            "ppt/presentation.xml": '<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId r:id="r2"/><p:sldId r:id="r1"/></p:sldIdLst></p:presentation>',
            "ppt/_rels/presentation.xml.rels": '<Relationships><Relationship Id="r1" Type="p/slide" Target="slides/slide1.xml"/><Relationship Id="r2" Type="p/slide" Target="slides/slide2.xml"/></Relationships>',
            "ppt/slides/slide1.xml": '<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>secondorderwitness</a:t></a:r></a:p></p:sld>',
            "ppt/slides/slide2.xml": '<p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>firstorderwitness</a:t></a:r></a:p></p:sld>',
        })
        pdf = root / "unsupported.pdf"
        pdf.write_bytes((Path(__file__).resolve().parents[1] / "fixtures/split/agent_document/policy.pdf").read_bytes())
        documents = (xlsx, docx, slides, pdf)
        originals = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in documents}
        state = base / "index-data"
        state.mkdir()
        fixture = clients.Fixture(binary.parent, base, cli=args.airkctl)
        assert fixture.binary == binary
        resources.callback(fixture.close)
        fixture.start()
        fixture.register("tables", root, state)

        def index():
            fixture.job("tables", "index")
            return fixture.published_status("tables")

        def search(query, **arguments):
            data = fixture.agent_read("tables", "search", {"query": query, **arguments})
            return data, data["result"]["output"]["results"]

        def passage(path, **selectors):
            data = fixture.agent_read("tables", "read_source", {"path": path, **selectors})
            value = data["result"]["output"]
            assert value["path"] == path and value["outcome"] == "found", value
            return value["locations"]

        indexed = index()
        # The completed publication settles setup before settings pagination.
        assert fixture.project_setting("tables", "extraction_policy")["configured_detail"] == "agent_lean"
        assert indexed["files"] == 3, indexed
        fixture.make_available_to_agents("tables")
        for filename, marker, location in [
            (xlsx.name, "REQ-9", {"WorksheetRow": {"sheet": "Requirements", "row": 14}}),
            (docx.name, "REQ-8", {"TableRow": {"table": 1, "row": 2}}),
        ]:
            _, hits = search(marker, path=[filename])
            hit, = [row for row in hits if row["citation"]["location"] == location]
            assert hit["content_hash"] == originals[filename], hit

        # Rich extraction retains saved formula text and cache observations.
        fixture.configure("tables", {"operation": "detail", "level": "balanced"})
        indexed = index()
        assert indexed["files"] == 3, indexed
        for number, witness in enumerate(("firstorderwitness", "secondorderwitness"), 1):
            _, hits = search(witness, path=[slides.name])
            assert len(hits) == 1 and hits[0]["citation"]["location"] == {"Slide": {"number": number}}, hits

        for address, text, present in [("C14", "1+1", True), ("D14", '""', True),
                                       ("E14", "1=1", False), ("F14", "2+2", False)]:
            cell, = passage(xlsx.name, sheet="Requirements", range=address)
            assert cell["cell"] == address and cell["formula"] == {"text": text, "cached": present}, cell
        continuation, = passage(xlsx.name, sheet="Requirements", range="B21")
        assert continuation["cell"] == "B21" and continuation["text"] == "Stored continuation", continuation

        header, = passage(docx.name, table=1, row=1)
        requirement, = passage(docx.name, table=1, row=2)
        assert header["location"] == {"TableRow": {"table": 1, "row": 1}} and "Requirement" in header["text"]
        assert requirement["location"] == {"TableRow": {"table": 1, "row": 2}} and "8 MiB" in requirement["text"]
        if fixture.named_index_scope:
            below_budget = fixture.agent_call(
                "tables", "search", {"query": "200", "path": [xlsx.name], "max_bytes": 4096},
                time.monotonic() + 90,
            )
            assert below_budget["error"]["code"] == "invalid_arguments", below_budget
        search_reply, hits = search(
            "200", path=[xlsx.name], max_bytes=16 * 1024 if fixture.named_index_scope else 4096,
        )
        assert hits[0]["citation"]["location"]["WorksheetRow"]["row"] == 14, hits
        assert len(json.dumps(search_reply, separators=(",", ":"), ensure_ascii=False).encode()) <= 4096
        revision = hits[0]["revision"]
        for path in documents:
            assert hashlib.sha256(path.read_bytes()).hexdigest() == originals[path.name], "Source file was modified"
        # Retrieval stays on indexed bytes until a successful new generation.
        xlsx.write_bytes(b"not a valid workbook")
        for name, worksheet in [
            ("wrong-part.xlsx", '<comments><sheetData><row><c t="inlineStr"><is><t>Fabricated wrong-part evidence</t></is></c></row></sheetData></comments>'),
            ("duplicate-values.xlsx", '<worksheet><sheetData><row><c><v>20</v><v>0</v></c></row></sheetData></worksheet>'),
        ]:
            write_package(root / name, {
                "xl/workbook.xml": '<workbook xmlns:r="r"><sheets><sheet name="Invalid" r:id="r1"/></sheets></workbook>',
                "xl/_rels/workbook.xml.rels": '<Relationships><Relationship Id="r1" Type="o/worksheet" Target="worksheets/spec.xml"/></Relationships>',
                "xl/worksheets/spec.xml": worksheet,
            })
        _, retained = search("200", path=[xlsx.name])
        assert retained[0]["revision"] == revision, retained
        changed = index()
        assert changed["publication"]["token"] != indexed["publication"]["token"], changed
        assert changed["files"] == 2, changed
        for marker in ("REQ-9", "Fabricated wrong-part evidence", "duplicate-values.xlsx"):
            _, replacement = search(marker)
            assert replacement == [], replacement
        _, unrelated = search("REQ-8", path=[docx.name])
        assert unrelated and unrelated[0]["path"] == docx.name, unrelated
    summary = {"schema": 1, "indexed_office_files": 3, "unsupported_files": 1,
               "source_bytes_preserved_before_replacement": True}
    if args.report:
        with args.report.open("x", encoding="utf-8") as destination:
            json.dump(summary, destination, indent=2)
    print("Office CLI smoke passed: original coordinates and bytes, formula caches, slide order, unsupported PDF and malformed workbooks.")


if __name__ == "__main__":
    main()
