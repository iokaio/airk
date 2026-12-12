# SPDX-License-Identifier: Apache-2.0
import hashlib
import importlib.util
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch
import urllib.error
import urllib.parse
import urllib.request

SCRIPT = Path(__file__).resolve().parents[1] / "model-build-inputs.py"
SPEC = importlib.util.spec_from_file_location("model_build_inputs", SCRIPT)
owner = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(owner)

REVISIONS = {
    "minilm": ("sentence-transformers/all-MiniLM-L6-v2", "10dbd2f06a8baf40ad285b037edda610c1b9a57c"),
    "gte": ("Alibaba-NLP/gte-reranker-modernbert-base", "f7481e6055501a30fb19d090657df9ec1f79ab2c"),
}
NAMES = ("model.safetensors", "config.json", "tokenizer.json")


class LoopbackPublisher:
    """Send the real requests over a local socket, keeping the original URL for redirect checks."""
    def __init__(self):
        self.requests = []
        self.routes = {}
        routes = self.routes
        self.credentials = []
        credentials = self.credentials

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                credentials.append((self.headers.get("Authorization"), self.headers.get("Cookie")))
                responses = routes[self.path]
                status, headers, body = responses.pop(0) if len(responses) > 1 else responses[0]
                self.send_response(status)
                for name, value in headers.items():
                    self.send_header(name, value)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        self.server = HTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.01})
        self.thread.start()
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), owner.NoRedirect())

    def open(self, request, timeout):
        if isinstance(request, str):
            request = urllib.request.Request(request)
        self.requests.append(request.full_url)
        parts = urllib.parse.urlsplit(request.full_url)
        local = urllib.parse.urlunsplit(("http", f"127.0.0.1:{self.server.server_port}", parts.path, parts.query, ""))
        return self.opener.open(urllib.request.Request(local, headers=dict(request.header_items())), timeout=timeout)

    def close(self):
        self.server.shutdown()
        self.thread.join()
        self.server.server_close()


class ModelBuildInputs(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.destination = Path(temporary.name).resolve() / "inputs"
        self.publisher = LoopbackPublisher()
        self.addCleanup(self.publisher.close)
        self.sources = []
        self.expected = {}
        for model, (repo, revision) in REVISIONS.items():
            for name in NAMES:
                body = f"bytes for {model}/{name}".encode()
                source = owner.Source(model, repo, revision, name, len(body), hashlib.sha256(body).hexdigest())
                self.sources.append(source)
                self.expected[f"{model}/{name}"] = body
                self.publisher.routes[urllib.parse.urlsplit(source.url).path] = [(200, {}, body)]
        self.first = self.sources[0]
        self.path = urllib.parse.urlsplit(self.first.url).path
        self.body = self.expected["minilm/model.safetensors"]
        stop_sleeping = patch.object(owner.time, "sleep")
        self.sleeps = stop_sleeping.start()
        self.addCleanup(stop_sleeping.stop)

    def fetch(self):
        with patch.object(owner, "inventory", return_value=self.sources):
            owner.fetch(self.destination, self.publisher)

    def contents(self):
        return {p.relative_to(self.destination).as_posix(): p.read_bytes()
                for p in self.destination.rglob("*") if p.is_file()}

    def assert_redirect_refused_before_writes(self, alias, outside):
        self.destination = alias / "missing-parent" / "inputs"
        with patch.object(Path, "mkdir", side_effect=AssertionError("fetch reached mkdir")):
            with self.assertRaisesRegex(ValueError, "Linked publisher input"):
                self.fetch()
        self.assertEqual(self.publisher.requests, [])
        self.assertEqual(list(outside.iterdir()), [])

    def test_refuses_symlinked_destination_ancestor_before_writes(self):
        outside = self.destination.parent / "outside"
        outside.mkdir()
        alias = self.destination.parent / "alias"
        try:
            alias.symlink_to(outside, target_is_directory=True)
        except OSError as error:
            if os.name == "nt" and error.winerror == 1314:
                self.skipTest("Windows account cannot create symbolic links")
            raise
        self.addCleanup(alias.unlink)
        self.assert_redirect_refused_before_writes(alias, outside)

    @unittest.skipUnless(os.name == "nt", "Windows directory junction")
    def test_refuses_junctioned_destination_ancestor_before_writes(self):
        outside = self.destination.parent / "outside"
        outside.mkdir()
        alias = self.destination.parent / "alias"
        subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-Command",
             "$ErrorActionPreference='Stop'; New-Item -ItemType Junction "
             "-Path $env:AIRK_JUNCTION_PATH -Target $env:AIRK_JUNCTION_TARGET | Out-Null"],
            env={**os.environ, "AIRK_JUNCTION_PATH": str(alias), "AIRK_JUNCTION_TARGET": str(outside)},
            check=True, timeout=30, capture_output=True,
        )
        self.addCleanup(alias.rmdir)
        self.assert_redirect_refused_before_writes(alias, outside)

    def test_real_inventory_is_exactly_six_immutable_publisher_urls(self):
        self.assertEqual(
            {source.url for source in owner.inventory()},
            {f"https://huggingface.co/{repo}/resolve/{revision}/{name}"
             for repo, revision in REVISIONS.values() for name in NAMES},
        )
        self.assertEqual(len(owner.inventory()), 6)

    def test_verified_files_have_the_converter_layout_and_can_be_reused_offline(self):
        args = [str(SCRIPT), "fetch", "--destination", str(self.destination)]
        with (patch.dict(os.environ, {"HF_TOKEN": "unused", "GH_TOKEN": "unused"}),
              patch.object(sys, "argv", args), patch.object(owner, "inventory", return_value=self.sources),
              patch.object(owner.urllib.request, "build_opener", return_value=self.publisher)):
            owner.main()
        self.assertEqual(self.publisher.credentials, [(None, None)] * 6)
        self.assertEqual(self.publisher.requests, [s.url for s in self.sources])
        self.assertEqual(self.contents(), self.expected)
        self.publisher.requests.clear()
        self.fetch()
        self.assertEqual(self.publisher.requests, [])
        self.assertEqual(self.contents(), self.expected)

    def test_verified_hub_and_weight_delivery_redirects(self):
        for source in self.sources:
            if source.name == "model.safetensors":
                location = "https://us.aws.cdn.hf.co/xet-bridge-us/" + "1" * 24 + "/" + source.digest + "?signed=abc"
            else:
                location = f"/api/resolve-cache/models/{source.repo}/{source.revision}/{source.name}?download=true"
            routes = self.publisher.routes
            source_path = urllib.parse.urlsplit(source.url).path
            target = urllib.parse.urlsplit(location)
            routes[target.path + "?" + target.query] = routes[source_path]
            routes[source_path] = [(302, {"Location": location}, b"")]
        self.fetch()
        self.assertEqual(len(self.publisher.requests), 12)
        self.assertEqual(self.contents(), self.expected)

    def test_unsafe_or_unpinned_redirect_is_never_contacted(self):
        cache = f"/api/resolve-cache/models/{self.first.repo}/{self.first.revision}/{self.first.name}"
        for target in ("http://huggingface.co" + cache, "https://huggingface.co.evil.invalid" + cache,
                       "https://token@huggingface.co" + cache, "https://huggingface.co:8080" + cache,
                       cache.replace(self.first.revision, "main"), cache.replace(self.first.name, "other.bin"),
                       "file:///tmp/local", "https://us.aws.cdn.hf.co/unrelated"):
            with self.subTest(target=target):
                self.publisher.requests.clear()
                self.publisher.routes[self.path] = [(307, {"Location": target}, b"")]
                with self.assertRaisesRegex(ValueError, "Untrusted publisher redirect"):
                    self.fetch()
                self.assertEqual(self.publisher.requests, [self.first.url])
                self.assertEqual(list(self.destination.iterdir()), [])
        self.sleeps.assert_not_called()

    def test_bad_bytes_and_lengths_are_final_and_no_inputs_are_published(self):
        last = self.sources[-1]
        last_path = urllib.parse.urlsplit(last.url).path
        good = self.expected[f"{last.model}/{last.name}"]
        for headers, body in [({}, b"x" * len(good)), ({}, good[:-1]), ({}, good + b"x"),
                              ({"Content-Length": str(len(good) - 1)}, good[:-1])]:
            with self.subTest(headers=headers, length=len(body)):
                self.publisher.requests.clear()
                self.publisher.routes[last_path] = [(200, headers, body), (200, {}, good)]
                with self.assertRaises(ValueError):
                    self.fetch()
                self.assertEqual(self.publisher.requests, [s.url for s in self.sources])
                self.assertEqual(list(self.destination.iterdir()), [])
        self.sleeps.assert_not_called()

    def test_existing_staged_name_is_preserved(self):
        stage = self.destination.parent / "minilm-model.safetensors"
        sentinel = b"existing staged bytes"
        stage.write_bytes(sentinel)

        with self.assertRaises(FileExistsError):
            owner.download(self.publisher, self.first, stage)

        self.assertEqual(stage.read_bytes(), sentinel)
        self.assertEqual(self.publisher.requests, [])
        self.sleeps.assert_not_called()

    def test_transient_http_error_and_interrupted_body_restart_the_file(self):
        self.publisher.routes[self.path] = [
            (503, {}, b""), (200, {"Content-Length": str(len(self.body))}, self.body[:3]),
            (200, {}, self.body),
        ]
        self.fetch()
        self.assertEqual(self.publisher.requests.count(self.first.url), 3)
        self.assertEqual(self.sleeps.call_count, 2)
        self.assertEqual(self.contents(), self.expected)

    def test_retries_stop_after_three_attempts(self):
        self.publisher.routes[self.path] = [(502, {}, b"")]
        with self.assertRaisesRegex(ValueError, "after 3 attempts"):
            self.fetch()
        self.assertEqual(self.publisher.requests, [self.first.url] * 3)
        self.assertEqual(self.sleeps.call_count, 2)
        self.assertEqual(list(self.destination.iterdir()), [])

    def test_permanent_http_and_certificate_errors_are_final(self):
        self.publisher.routes[self.path] = [(404, {}, b"")]
        with self.assertRaisesRegex(ValueError, "HTTP 404"):
            self.fetch()
        self.assertEqual(self.publisher.requests, [self.first.url])
        with patch.object(self.publisher, "open", side_effect=urllib.error.URLError(ssl.SSLCertVerificationError())) as open_request:
            with self.assertRaises(urllib.error.URLError):
                self.fetch()
            open_request.assert_called_once()
        self.sleeps.assert_not_called()

    def test_corrupt_existing_input_is_preserved_and_fails_verification(self):
        self.fetch()
        first = self.destination / self.first.model / self.first.name
        first.write_bytes(b"x" * self.first.size)
        self.publisher.requests.clear()
        with self.assertRaisesRegex(ValueError, "Existing publisher input differs"):
            self.fetch()
        self.assertEqual(first.read_bytes(), b"x" * self.first.size)
        self.assertEqual(self.publisher.requests, [])


if __name__ == "__main__":
    unittest.main()
