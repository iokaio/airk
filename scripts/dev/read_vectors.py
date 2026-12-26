# SPDX-License-Identifier: Apache-2.0
"""Derive the pinned digests of scoped reads independently of the Rust code.

The digests follow the read contract: `framed_digest` is SHA-256 over
`AIRK-DIGEST-1\\0`, then each of the domain and the fields as an 8-byte
big-endian length and its bytes. The JSON fields are written out here by hand
in the order the contract lists them, so the Rust vector tests compare their
encoders against text they did not produce.

Run `python -I scripts/dev/read_vectors.py` to print, one per line:

- `search`, `overview`, `map` and `outline`: the request digest, the state
  digest and the page token of `crates/airk-core/src/evidence_read/tests.rs`;
- `scope`: the scope digests of `crates/airk-core/tests/read_scope_vectors.rs`;
- `authority`: the fingerprints of `fixtures/split/i1/selection_authority.json`
  and `fixtures/split/agents/open_access.json`, and the same authorities with
  an agent's denial, which `crates/airk-kernel/src/scoped_reads.rs` pins;
- `combined`: the selection identity of
  `crates/airk-core/src/combined_reads/tests.rs`;
- `reference`: the `ref_` tokens of `crates/airk-core/src/evidence_read/tests.rs`,
  `crates/airk-core/src/evidence_reference/tests.rs`,
  `crates/airk-core/tests/change_map_vectors.rs`,
  `crates/airk-kernel/src/change_map/rules_tests.rs` and
  `crates/airkctl/src/cli/reads/tests/map.rs`.

Nothing is read or written.
"""

import base64
import hashlib
import struct

INDEX = "idx_" + "01" * 16
REVISION = "airk-r1:" + "02" * 16 + ":4:" + "05" * 32


def framed(domain: str, *fields: str | bytes) -> bytes:
    digest = hashlib.sha256()
    digest.update(b"AIRK-DIGEST-1\0")
    for field in (domain, *fields):
        data = field.encode() if isinstance(field, str) else field
        digest.update(struct.pack(">Q", len(data)))
        digest.update(data)
    return digest.digest()


def show(name: str, value: bytes) -> None:
    print(name, value.hex())


def location(index: str, source: str, path: str) -> str:
    """A `Location` whose identities are the given 32 hexadecimal digits."""
    return (
        f'{{"index_id":"idx_{index}","source_root_id":"src_{source}",'
        f'"path":"{path}"}}'
    )


def arm(at: str, repository: str = "null") -> str:
    return f'{{"at":{at},"repository":{repository}}}'


def token(
    name: str,
    operation: str,
    versions: list[str],
    position: int,
    time_ms: int = 120_000,
) -> None:
    """The digests and the page token of one worked sequence."""
    request = framed(
        "airk/read-request/1",
        '{"kind":"named","name":"group:Payouts"}',
        "{}",
        operation,
        f'{{"time_ms":{time_ms},"max_bytes":262144}}',
    )
    publications = f'[{{"index_id":"{INDEX}","revision":"{REVISION}"}}]'
    listed = "[" + ",".join(f'"{version}"' for version in versions) + "]"
    state = framed("airk/read-state/1", bytes([0x0D]) * 32, publications, listed)
    page = bytes([1]) + request[:16] + state[:16] + struct.pack(">I", position)
    show(f"{name} request", request)
    show(f"{name} state", state)
    print(f"{name} token", "p_" + page.hex())


def number(value: int) -> bytes:
    """Seven bits in each byte, the lowest first; the high bit says more."""
    out = bytearray()
    while value >= 0x80:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    return bytes([*out, value])


def text(value: str) -> bytes:
    return number(len(value.encode())) + value.encode()


def reference(
    name: str,
    ids: tuple[int, int, int],
    path: str,
    locator: bytes,
    cells: str | None = None,
) -> None:
    """One reference; `ids` repeat a byte for folder, source root and hash."""
    index, source, content = ids
    body = b"\x01" + bytes([index]) * 16 + bytes([source]) * 16
    body += bytes([content]) * 32 + text(path) + locator
    body += b"\0" if cells is None else b"\x01" + text(cells)
    body += framed("airk/evidence-reference/1", body)[:8]
    print(f"reference {name}", "ref_" + base64.urlsafe_b64encode(body).decode().rstrip("="))


def lines(start: int, end: int) -> bytes:
    return b"\0" + number(start) + number(end)


def references() -> None:
    wire = (0x01, 0x03, 0x04)
    reference("search", wire, "src/payout.rs", lines(12, 12))
    reference("read", wire, "src/payout.rs", lines(10, 12))
    reference("long lines", wire, "src/payout.rs", lines(127, 100_000))
    reference("block", wire, "a.docx", b"\x01" + number(300))
    reference("slide", wire, "a.pptx", b"\x02" + number(3))
    reference("table row", wire, "a.docx", b"\x03" + number(2) + number(200))
    sheet = b"\x04" + number(18) + text("Payouts")
    reference("cells", wire, "Payments.xlsx", sheet, "D18")
    vectors = (0x11, 0x33, 0x66)
    reference("map writer", vectors, "src/csv.rs", lines(6, 6))
    reference("map model", vectors, "src/model.rs", lines(3, 3))
    reference("map caller", vectors, "src/caller.rs", lines(3, 3))
    command = (0x01, 0x05, 0x04)
    reference("command line", command, "src/csv.rs", lines(87, 89))
    reference("command cell", command, "Payments.xlsx", sheet, "D18")


def scope(
    source_revision: int = 3,
    policy_epoch: int = 2,
    policy: str = "a",
    group_revision: int = 4,
    availability: int = 19,
) -> bytes:
    """An agent's read of a mixed selection: two folders and two groups."""

    def at(folder: str, source: str, path: str) -> str:
        return location(folder * 32, source * 32, path)

    first = (
        f'{{"index_id":"idx_{"1" * 32}","source_revision":{source_revision},'
        f'"policy_epoch":{policy_epoch},"policy_digest":"{policy * 64}","include":['
        + ",".join(
            [
                arm(at("1", "3", "apps")),
                arm(
                    at("1", "3", "apps/payments-api/src"),
                    at("1", "3", "apps/payments-api"),
                ),
                arm(at("1", "4", "")),
            ]
        )
        + f'],"exclude":[{at("1", "3", "apps/old")},{at("1", "4", "drafts")}]}}'
    )
    second = (
        f'{{"index_id":"idx_{"2" * 32}","source_revision":1,"policy_epoch":0,'
        '"policy_digest":null,"include":['
        + arm(at("2", "5", ""), at("2", "5", ""))
        + '],"exclude":[]}'
    )
    base = (
        f'{{"kind":"selection","folders":["idx_{"1" * 32}","idx_{"2" * 32}"],'
        f'"groups":[{{"group_id":"prj_{"7" * 32}","revision":{group_revision}}},'
        f'{{"group_id":"prj_{"8" * 32}","revision":2}}]}}'
    )
    return framed(
        "airk/read-scope/1",
        f'{{"audience":"agent","base":{base},"availability_revision":{availability},'
        f'"members":[{first},{second}]}}',
    )


def selection_scope(owner: str, nonce: bool = True) -> str:
    held = (
        f'"grant_nonce":"{"0a" * 16}","service_instance":"{"0b" * 16}",'
        if nonce
        else ""
    )
    return (
        f'{{"owner":"{owner}",{held}"scope_identity":"{"0c" * 32}",'
        '"catalog_revision":5}'
    )


FOLDER = "02" * 16
PRIMARY = "03" * 16
DOCS = "04" * 16
PROJECT = "prj_" + "01" * 16
DENIED = location(FOLDER, PRIMARY, "private")


def selection_authority(owner: str, withheld: str, availability: str) -> str:
    whole = f'{{"include":{arm(location(FOLDER, PRIMARY, ""))}}}'
    return (
        f'{{"schema":2,"backing":"{"06" * 32}","index_id":"idx_{FOLDER}",'
        f'"project_ids":["{PROJECT}"],"selection":{selection_scope(owner)},'
        f'"arms":[["{PROJECT}",{whole}]],"exclude":[],{withheld}'
        f'"availability_revision":{availability},"scope":"{"0d" * 32}",'
        f'"sources":[{{"source_root_id":"src_{PRIMARY}",'
        '"original_root":"/srv/airk/source"}],'
        f'"membership_revisions":[["{PROJECT}",2]],"source_revision":3,'
        '"policy_epoch":0,"policy_digest":null}'
    )


def open_authority(withheld: str) -> str:
    arms = ",".join(
        f'{{"include":{arm(location(FOLDER, source, ""))}}}'
        for source in (PRIMARY, DOCS)
    )
    return (
        f'{{"schema":2,"backing":"{"06" * 32}","index_id":"idx_{FOLDER}",'
        f'"selection":{selection_scope("agent")},"member":{{"index_id":"idx_{FOLDER}",'
        f'"arms":[{arms}],"exclude":[]{withheld}}},"scope":"{"0d" * 32}",'
        f'"sources":[{{"source_root_id":"src_{PRIMARY}",'
        f'"original_root":"/srv/airk/source"}},{{"source_root_id":"src_{DOCS}",'
        '"original_root":"/srv/airk/docs"}],"source_revision":3,'
        '"policy_epoch":0,"policy_digest":null}'
    )


def authorities() -> None:
    selection = "airk/scoped-read-authority/selection/2"
    opened = "airk/scoped-read-authority/open/2"
    show(
        "authority selection fixture",
        framed(selection, selection_authority("window", "", "null")),
    )
    show(
        "authority selection denied",
        framed(
            selection,
            selection_authority("agent", f'"withheld":[{DENIED}],', "41"),
        ),
    )
    show("authority open fixture", framed(opened, open_authority("")))
    show(
        "authority open denied",
        framed(opened, open_authority(f',"withheld":[{DENIED}]')),
    )


def combined(owner: str, withheld: str) -> bytes:
    """One group that reaches `api` of one folder, less `api/old`."""
    folder = "01" * 16
    old = location(folder, folder, "api/old")
    held = (
        f'"arms":[{{"include":{arm(location(folder, folder, "api"))}}}],'
        f'"exclude":[{old}]{withheld}'
    )
    grant = (
        f'{{"project_id":"{PROJECT}","index_id":"idx_{folder}","revision":1,{held},'
        '"source_revision":1,"policy_epoch":0,"policy_digest":null}'
    )
    return framed(
        "airk/combined-selection/2",
        f'{{"project_ids":["{PROJECT}"],"members":[{{"index_id":"idx_{folder}",'
        f'"memberships":[{grant}],"scope":{{"index_id":"idx_{folder}",{held}}}}}],'
        f'"selection":{selection_scope(owner, nonce=False)},'
        '"member_availability":"report"}',
    )


def main() -> None:
    token(
        "search",
        '{"op":"search","input":{"query":"payout","match":"terms","kind":null,'
        '"filters":{},"order":"best","limit":1,"detail":false}}',
        [
            "airk.agent.find/2",
            "airk.rank-fusion.rrf-equal/1",
            "airk.rank.selected-evidence/1",
        ],
        1,
    )
    # The overview's sequence depends on every rule, the briefing selection
    # version and the profile's shape.
    token(
        "overview",
        '{"op":"overview","input":{"focus":"components","brief":false,"limit":1}}',
        [
            "airk.profile.brief/2",
            "airk.profile.cargo-manifest/1",
            "airk.profile.composer-manifest/1",
            "airk.profile.dotnet-project/1",
            "airk.profile.dotnet-solution/1",
            "airk.profile.entry-names/1",
            "airk.profile.go-module/1",
            "airk.profile.guidance-paths/1",
            "airk.profile.layout-directories/1",
            "airk.profile.lockfile-resolved/1",
            "airk.profile.npm-manifest/1",
            "airk.profile.office-locations/1",
            "airk.profile.python-pyproject/1",
            "airk.profile.requirement-ids/1",
            "airk.profile.stack-languages/1",
            "airk.profile.test-files/1",
            "airk.profile.tests-catalog/1",
            "airk.profile/1",
        ],
        1,
    )
    # A map's sequence depends on the rules that ran and on the shape of its rows.
    token(
        "map",
        '{"op":"map","input":{"subject":{"kind":"target","target":"settle_payout"},'
        '"focus":null,"filters":{},"order":"best","limit":4}}',
        [
            "airk.map.document/1",
            "airk.map.evidence/1",
            "airk.map.order/1",
            "airk.map.target/1",
        ],
        4,
    )
    token(
        "outline",
        '{"op":"read","input":{"folder":null,"path":"src/payout.rs","ref":null,'
        '"outline":true,"lines":null,"section":null,"slide":null,"block":null,'
        '"table":null,"row":null,"sheet":null,"range":null,"header":null,'
        '"phrase":null,"detail":false}}',
        ["airk.evidence.outline/1"],
        128,
        time_ms=5_000,
    )
    show("scope baseline", scope())
    show("scope source-revision", scope(source_revision=4))
    show("scope policy-epoch", scope(policy_epoch=3))
    show("scope policy-digest", scope(policy="b"))
    show("scope group-revision", scope(group_revision=5))
    show("scope availability", scope(availability=20))
    authorities()
    show("combined window", combined("window", ""))
    denied = location("01" * 16, "01" * 16, "api/private")
    show("combined agent denied", combined("agent", f',"withheld":[{denied}]'))
    references()


if __name__ == "__main__":
    main()
