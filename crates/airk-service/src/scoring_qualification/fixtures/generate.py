# SPDX-License-Identifier: Apache-2.0
"""Generate offline-only synthetic Fulcio, CT and Rekor qualification fixtures."""

import argparse
import base64
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import struct

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID, ObjectIdentifier


REPO = "https://github.com/iokaio/airk"
WORKFLOW = f"{REPO}/.github/workflows/github-release.yml@refs/heads/staging"
ISSUER = "https://token.actions.githubusercontent.com"
INVOCATION = f"{REPO}/actions/runs/1234/attempts/2"
LOG = "rekor.scoring-fixture.invalid"
START = datetime(2025, 1, 1, tzinfo=timezone.utc)
SIGNED = datetime(2025, 3, 1, 12, 1, tzinfo=timezone.utc)
PROOF = b'{"fictional":"Workbench scoring proof bytes"}'
COMMIT = "a" * 40
TREE = "b" * 40


def b64(data):
    return base64.b64encode(data).decode("ascii")


def json_bytes(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True).encode()


def key():
    return ec.generate_private_key(ec.SECP256R1())


def spki(private_key):
    return private_key.public_key().public_bytes(
        serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo
    )


def sign(private_key, message):
    return private_key.sign(message, ec.ECDSA(hashes.SHA256()))


def tlv(tag, content):
    size = len(content)
    digits = size.to_bytes(max(1, (size.bit_length() + 7) // 8), "big")
    length = digits if size < 128 else bytes([0x80 | len(digits)]) + digits
    return bytes([tag]) + length + content


def text_extension(builder, suffix, value):
    oid = ObjectIdentifier(f"1.3.6.1.4.1.57264.1.{suffix}")
    return builder.add_extension(x509.UnrecognizedExtension(oid, tlv(12, value.encode())), False)


def name(text):
    return x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, text)])


def make_ca(private_key):
    ca = name("Offline scoring fixture Fulcio")
    return (x509.CertificateBuilder()
            .subject_name(ca).issuer_name(ca).public_key(private_key.public_key())
            .serial_number(1).not_valid_before(START)
            .not_valid_after(datetime(2099, 1, 1, tzinfo=timezone.utc))
            .add_extension(x509.BasicConstraints(ca=True, path_length=0), True)
            .add_extension(x509.KeyUsage(False, False, False, False, False, True, True, False, False), True)
            .sign(private_key, hashes.SHA256()))


def make_leaf(ca, ca_key, log_key, leaf_key, workflow, repo_id):
    builder = (x509.CertificateBuilder()
               .subject_name(x509.Name([])).issuer_name(ca.subject)
               .public_key(leaf_key.public_key()).serial_number(2)
               .not_valid_before(SIGNED.replace(minute=0))
               .not_valid_after(SIGNED.replace(minute=10))
               .add_extension(x509.BasicConstraints(ca=False, path_length=None), True)
               .add_extension(x509.KeyUsage(True, False, False, False, False, False, False, False, False), True)
               .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.CODE_SIGNING]), False)
               .add_extension(x509.SubjectAlternativeName([x509.UniformResourceIdentifier(workflow)]), True))
    for oid, value in [(8, ISSUER), (11, "github-hosted"), (12, REPO), (13, COMMIT),
                       (15, repo_id), (17, "152147161"), (20, "workflow_dispatch"),
                       (21, INVOCATION)]:
        builder = text_extension(builder, oid, value)
    tbs = builder.sign(ca_key, hashes.SHA256()).tbs_certificate_bytes
    timestamp = struct.pack(">Q", int(SIGNED.timestamp()) * 1000)
    ct_input = (b"\x00\x00" + timestamp + b"\x00\x01"
                + hashlib.sha256(spki(ca_key)).digest() + len(tbs).to_bytes(3, "big")
                + tbs + b"\x00\x00")
    signature = sign(log_key, ct_input)
    sct = (b"\x00" + hashlib.sha256(spki(log_key)).digest() + timestamp + b"\x00\x00\x04\x03"
           + struct.pack(">H", len(signature)) + signature)
    sct_entry = struct.pack(">H", len(sct)) + sct
    sct_list = struct.pack(">H", len(sct_entry)) + sct_entry
    sct_oid = ObjectIdentifier("1.3.6.1.4.1.11129.2.4.2")
    return builder.add_extension(x509.UnrecognizedExtension(sct_oid, tlv(4, sct_list)), False).sign(
        ca_key, hashes.SHA256()
    )


def dsse(leaf_key, payload):
    payload_type = b"application/vnd.in-toto+json"
    pae = b" ".join((b"DSSEv1", str(len(payload_type)).encode(), payload_type,
                     str(len(payload)).encode(), payload))
    signature = sign(leaf_key, pae)
    envelope = {"payloadType": payload_type.decode(), "payload": b64(payload),
                "signatures": [{"sig": b64(signature)}]}
    return envelope, signature


def transparency(log_key, certificate, envelope, signature, payload):
    log_id = hashlib.sha256(spki(log_key)).digest()
    body = json_bytes({
        "apiVersion": "0.0.1",
        "kind": "dsse",
        "spec": {
            "envelopeHash": {"algorithm": "sha256", "value": hashlib.sha256(json_bytes(envelope)).hexdigest()},
            "payloadHash": {"algorithm": "sha256", "value": hashlib.sha256(payload).hexdigest()},
            "signatures": [{"signature": b64(signature),
                            "verifier": b64(certificate.public_bytes(serialization.Encoding.PEM))}],
        },
    })
    root = b64(hashlib.sha256(b"\x00" + body).digest())
    checkpoint = f"{LOG} - 1\n1\n{root}\n"
    checkpoint_signature = b64(log_id[:4] + sign(log_key, checkpoint.encode()))
    integrated_time = int(SIGNED.timestamp())
    set_bytes = json_bytes(dict(body=b64(body), integratedTime=integrated_time, logID=log_id.hex(), logIndex=0))
    return {
        "logIndex": "0", "logId": {"keyId": b64(log_id)}, "kindVersion": {"kind": "dsse", "version": "0.0.1"},
        "integratedTime": str(integrated_time), "canonicalizedBody": b64(body),
        "inclusionPromise": {"signedEntryTimestamp": b64(sign(log_key, set_bytes))},
        "inclusionProof": {"logIndex": "0", "treeSize": "1", "rootHash": root, "hashes": [],
                           "checkpoint": {"envelope": f"{checkpoint}\n— {LOG} {checkpoint_signature}\n"}},
    }


def log_row(host, private_key):
    return {
        "baseUrl": f"https://{host}", "hashAlgorithm": "SHA2_256",
        "publicKey": {"rawBytes": b64(spki(private_key)), "keyDetails": "PKIX_ECDSA_P256_SHA_256",
                      "validFor": {"start": "2025-01-01T00:00:00Z"}},
        "logId": {"keyId": b64(hashlib.sha256(spki(private_key)).digest())},
    }


def oid(dotted):
    arcs = [int(x) for x in dotted.split(".")]
    encoded = bytearray()
    for arc in [40 * arcs[0] + arcs[1], *arcs[2:]]:
        chunks = [arc & 127]
        while arc >= 128:
            arc >>= 7
            chunks.append(128 | (arc & 127))
        encoded.extend(reversed(chunks))
    return tlv(6, bytes(encoded))


def sequence(*items):
    return tlv(0x30, b"".join(items))


def make_tsa(ca, ca_key, tsa_key):
    return (x509.CertificateBuilder()
            .subject_name(name("Offline scoring fixture TSA")).issuer_name(ca.subject)
            .public_key(tsa_key.public_key()).serial_number(3).not_valid_before(START)
            .not_valid_after(datetime(2099, 1, 1, tzinfo=timezone.utc))
            .add_extension(x509.BasicConstraints(ca=False, path_length=None), True)
            .add_extension(x509.KeyUsage(True, False, False, False, False, False, False, False, False), True)
            .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.TIME_STAMPING]), True)
            .sign(ca_key, hashes.SHA256()))


def rfc3161_token(tsa, private_key, dsse_signature):
    sha256 = sequence(oid("2.16.840.1.101.3.4.2.1"))
    tst_info_oid = oid("1.2.840.113549.1.9.16.1.4")
    one = tlv(2, b"\x01")
    tst_info = sequence(
        one, oid("1.2.3.4"),
        sequence(sha256, tlv(4, hashlib.sha256(dsse_signature).digest())), one,
        tlv(24, SIGNED.strftime("%Y%m%d%H%M%SZ").encode("ascii")),
    )
    cert_sha256 = hashlib.sha256(tsa.public_bytes(serialization.Encoding.DER)).digest()
    signed_attributes = b"".join(sorted([
        sequence(oid("1.2.840.113549.1.9.3"), tlv(0x31, tst_info_oid)),
        sequence(oid("1.2.840.113549.1.9.4"), tlv(0x31, tlv(4, hashlib.sha256(tst_info).digest()))),
        sequence(oid("1.2.840.113549.1.9.16.2.47"), tlv(0x31, sequence(sequence(sequence(tlv(4, cert_sha256)))))),
    ]))
    signer_info = sequence(
        one, sequence(tsa.issuer.public_bytes(), tlv(2, b"\x03")), sha256,
        tlv(0xA0, signed_attributes), sequence(oid("1.2.840.10045.4.3.2")),
        tlv(4, sign(private_key, tlv(0x31, signed_attributes))),
    )
    signed_data = sequence(
        tlv(2, b"\x03"), tlv(0x31, sha256),
        sequence(tst_info_oid, tlv(0xA0, tlv(4, tst_info))), tlv(0x31, signer_info),
    )
    return sequence(oid("1.2.840.113549.1.7.2"), tlv(0xA0, signed_data))


def generate(output):
    ca_key, ct_key, rekor_key, leaf_key = (key() for _ in range(4))
    ca = make_ca(ca_key)
    tsa_key = key()
    tsa = make_tsa(ca, ca_key, tsa_key)
    payload = json_bytes({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{"name": "scoring-qualification.json", "digest": {"sha256": hashlib.sha256(PROOF).hexdigest()}}],
        "predicateType": f"{REPO}/attestations/scoring-qualification/v1",
        "predicate": {"releaseTag": "v1.9.0", "target": "x86_64-pc-windows-msvc",
                      "sourceCommit": COMMIT, "sourceTree": TREE, "invocationId": INVOCATION},
    })
    envelope, signature = dsse(leaf_key, payload)
    trusted_root = {
        "mediaType": "application/vnd.dev.sigstore.trustedroot+json;version=0.1",
        "certificateAuthorities": [{
            "uri": "https://fulcio.scoring-fixture.invalid",
            "certChain": {"certificates": [{"rawBytes": b64(ca.public_bytes(serialization.Encoding.DER))}]},
            "validFor": {"start": "2025-01-01T00:00:00Z"},
        }],
        "tlogs": [log_row(LOG, rekor_key)],
        "ctlogs": [log_row("ct.scoring-fixture.invalid", ct_key)],
        "timestampAuthorities": [{
            "uri": "https://tsa.scoring-fixture.invalid",
            "certChain": {"certificates": [
                {"rawBytes": b64(cert.public_bytes(serialization.Encoding.DER))} for cert in (tsa, ca)
            ]},
            "validFor": {"start": "2025-01-01T00:00:00Z"},
        }],
    }
    (output / "root.json").write_bytes(json_bytes(trusted_root) + b"\n")
    for filename, workflow, repo_id in [
        ("valid.json", WORKFLOW, "1418150478"),
        ("wrong-workflow.json", WORKFLOW.replace("/staging", "/main"), "1418150478"),
        ("wrong-repository.json", WORKFLOW, "9999999"),
    ]:
        leaf = make_leaf(ca, ca_key, ct_key, leaf_key, workflow, repo_id)
        bundle = {
            "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
            "dsseEnvelope": envelope,
            "verificationMaterial": {
                "certificate": {"rawBytes": b64(leaf.public_bytes(serialization.Encoding.DER))},
                "tlogEntries": [transparency(rekor_key, leaf, envelope, signature, payload)],
            },
        }
        (output / filename).write_bytes(json_bytes(bundle) + b"\n")
        if filename == "valid.json":
            material = bundle["verificationMaterial"]
            del material["tlogEntries"][0]["inclusionPromise"]
            material["timestampVerificationData"] = {
                "rfc3161Timestamps": [{"signedTimestamp": b64(rfc3161_token(tsa, tsa_key, signature))}]
            }
            (output / "valid-rfc3161.json").write_bytes(json_bytes(bundle) + b"\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    generate(parser.parse_args().output)
