# SPDX-License-Identifier: Apache-2.0
"""Generate the I3 admin HTTP contract fixtures (split C5).

Writes the path, peer, and cross-plane credential fixtures, headers,
envelopes, and Admin operation vectors beside this file. Decision 20 local
admission uses the separate Rust-owned local_trust_cases.json. The generated
launch_exchange.json retains the historical A1 transcript.

Every expectation below is a reviewed statement of docs/split/contracts.md §4
as amended by §4.11 and docs/split/security-review-i3.md (H1, M1, M2, M3 CSP,
L1-L9, I3-I5), written literally per case and independently of the Rust code
in crates/airk-endpoint/src/admin_contract/. Nothing here evaluates admission
rules; expected outcomes are typed by hand.

    python fixtures/split/i3/admission_cases.py          # rewrite the JSON
    python fixtures/split/i3/admission_cases.py --check  # exit 1 on drift
"""
import argparse
import base64
import json
from pathlib import Path
import sys

HERE = Path(__file__).parent
GENERATOR = "fixtures/split/i3/admission_cases.py"
CONTRACT = "docs/split/contracts.md §4, §4.11; docs/split/security-review-i3.md"
PORT = 57421
HOST = "127.0.0.1:57421"
ORIGIN = "http://127.0.0.1:57421"  # local trust plan C: plain HTTP on loopback
NOW = 50_000_000
COOKIE = base64.urlsafe_b64encode(bytes(range(32))).rstrip(b"=").decode()
CODE = base64.urlsafe_b64encode(bytes(range(32, 64))).rstrip(b"=").decode()
CSRF = base64.urlsafe_b64encode(bytes(range(64, 96))).rstrip(b"=").decode()
INSTANCE = "e1" * 16
JAR = "airk_admin=" + COOKIE  # local trust plan C: no __Host- prefix, no Secure


def admit(route, touches_idle=False):
    return {"outcome": "admit", "route": route, "touches_idle": touches_idle}


def refuse(status, code):
    return {"outcome": "refuse", "status": status, "code": code}


PEER_REFUSED = refuse(403, "admin_peer_refused")
RETIRED = {"kind": "retired"}
EXCHANGE = {"kind": "exchange"}
LIVE = {"created_at_ms": NOW - 60_000, "last_used_at_ms": NOW - 1_000, "same_instance": True, "token_matches": True}


def PAGE(page):
    return {"kind": "page", "page": page}


def api(target, **fields):
    """A same-origin fetch in the historical A1 transcript."""
    request = {"listener_port": PORT, "now_ms": NOW, "method": "POST", "target": target, "host": [HOST],
               "origin": [ORIGIN], "sec_fetch_site": ["same-origin"], "sec_fetch_mode": "cors",
               "sec_fetch_dest": "empty", "content_type": ["application/json"], "content_length": 2,
               "cookie": [JAR], "csrf_headers": 1, "peer": "same_user"}
    request.update(fields)
    return request


def exchange_request(**fields):
    request = api("/admin/api/v1/session", cookie=[], csrf_headers=0, content_length=60)
    request.update(fields)
    return request


def case(name, request, expect, session=None):
    return {"name": name, "request": request, "session": session, "expect": expect}


def path(target, expect):
    return {"target": target, "expect": expect}


def route(value):
    return {"match": "route", "route": value}


def path_cases():
    gone = {"match": "not_found"}
    other = {"match": "not_admin"}
    yield path("/admin", route(PAGE("landing")))
    yield path("/admin/", route(PAGE("landing")))
    for target, page in (("/admin/workbench", "workbench"), ("/admin/manage/folders", "folders"),
                         ("/admin/manage/groups", "groups"), ("/admin/manage/diagnostics", "diagnostics"),
                         ("/admin/manage/agents", "agents"), ("/admin/manage/usage", "usage"),
                         ("/admin/help", "help"),
                         ("/admin/help/service.stopped", "help"), ("/admin/help/" + "a" * 64, "help")):
        yield path(target, route(PAGE(page)))
    # Addresses of an earlier release: one redirect, no handler behind it.
    for target in ("/admin/spaces/service/manage/index-library", "/admin/spaces/", "/admin/spaces/x/workbench/search",
                   "/admin/spaces", "/admin/spaces?q=x", "/admin/spaces/a?b", "/admin/spaces/x/workbench/search?q=a%20b&open=1"):
        yield path(target, route(RETIRED))
    yield path("/admin/launch", gone)
    yield path("/admin/assets/app.3f2a9c.js", route({"kind": "asset", "name": "app.3f2a9c.js"}))
    yield path("/admin/assets/inter-latin_400.woff2", route({"kind": "asset", "name": "inter-latin_400.woff2"}))
    yield path("/admin/assets/" + "a" * 128, route({"kind": "asset", "name": "a" * 128}))
    yield path("/admin/api/v1/session", gone)
    yield path("/admin/api/v1/session/logout", route({"kind": "logout"}))
    yield path("/admin/api/v1/session/opening", route({"kind": "opening"}))
    yield path("/admin/api/v1/call/storage.purge", route({"kind": "call", "operation": "storage.purge"}))
    yield path("/admin/api/v1/call/catalog.index_setup_draft",
               route({"kind": "call", "operation": "catalog.index_setup_draft"}))
    yield path("/admin/api/v1/call/" + "a" * 30 + "." + "b" * 33, route({"kind": "call",
                                                                       "operation": "a" * 30 + "." + "b" * 33}))
    # An earlier address without a route answers like every unknown address.
    yield path("/admin/api/v1/events", gone)
    yield path("/admin/api/v1/workbench/bootstrap", gone)
    yield path("/admin/api/v1/workbench/renew", gone)
    yield path("/admin/api/v1/workbench/bootstrap#synthetic", gone)
    yield path("/admin/api/v1/workbench/bootstrap/", gone)
    yield path("/admin/api/v1/workbench/renew?credential=synthetic", gone)
    for target in ("/admin/workbench/", "/admin/workbench?q=x", "/admin/workbench#open=x", "/admin/manage",
                   "/admin/manage/", "/admin/manage/usage/", "/admin/manage/folders/x", "/admin/help/", "/admin/help/A",
                   "/admin/help/a/b", "/admin/help/..", "/admin/help/a..b", "/admin/help/" + "a" * 65, "/admin/spacesuit",
                   "/admin/spaces.old/a", "/admin/spaces/%2e%2e/x", "/admin/api/v1/spaces/x/events", "/admin/api/v1/session/opening/"):
        yield path(target, gone)
    for target in ("/admin//", "/admin/launch/", "/admin/launch?c=x", "/admin/launch#c=x", "/admin/assets/",
                   "/admin/assets/../secret", "/admin/assets/.hidden", "/admin/assets/app.js.", "/admin/assets/a..b.js",
                   "/admin/assets/App.js", "/admin/assets/sub/app.js", "/admin/assets/%2e%2e/x", "/admin/%2e%2e/mcp",
                   "/admin/%2E%2E/mcp", "/admin/%252e/x", "/admin\\launch", "/admin/assets/app.js;v=1",
                   "/admin/launch\u0000", "/admin/lаunch", "/admin/./launch", "/admin/api/v1/call/",
                   "/admin/api/v1/call/stop", "/admin/api/v1/call/service..stop", "/admin/api/v1/call/service.stop.",
                   "/admin/api/v1/call/1service.stop", "/admin/api/v1/call/service.Stop",
                   "/admin/api/v1/call/" + "a" * 32 + "." + "b" * 32, "/admin/api/v2/session",
                   "/admin/API/v1/session", "/adminx", "/admin-x", "/admin/assets/" + "a" * 129,
                   "/admin/api/v1/session/", "/admin/api/v1/call/service.stop/extra", "/admin/~/launch"):
        yield path(target, gone)
    for target in ("/mcp", "/api/v1/tools", "/", "*", "http://127.0.0.1:57421/admin/", "/ADMIN", "", "/Admin/"):
        yield path(target, other)


def cookie_cases():
    yield {"headers": [], "admin_cookies": 0}
    yield {"headers": [JAR], "admin_cookies": 1}
    yield {"headers": ["a=1; " + JAR + "; b=2"], "admin_cookies": 1}
    yield {"headers": [JAR + "; airk_admin=other"], "admin_cookies": 2}
    yield {"headers": [JAR, "airk_admin=other"], "admin_cookies": 2}
    yield {"headers": ["AIRK_ADMIN=" + COOKIE], "admin_cookies": 0}
    # Local trust plan C: the old __Host- cookie of an HTTPS build is another name.
    yield {"headers": ["__Host-airk_admin=" + COOKIE], "admin_cookies": 0}
    yield {"headers": ["airk_admin"], "admin_cookies": 0}
    yield {"headers": ["airk_admin="], "admin_cookies": 1}
    yield {"headers": ["  airk_admin =" + COOKIE + ";"], "admin_cookies": 1}
    yield {"headers": ["x=airk_admin=" + COOKIE], "admin_cookies": 0}


def bearer_plane_cases():
    yield {"headers": [JAR], "expect": {"status": 403, "code": "cookie_on_bearer_plane"}}
    yield {"headers": ["session=abc; theme=dark"], "expect": None}
    yield {"headers": ["AIRK_ADMIN=" + COOKIE], "expect": None}
    yield {"headers": [], "expect": None}


def peer_cases():
    sid, other_sid = "S-1-5-21-1000-2000-3000-1001", "S-1-5-21-1000-2000-3000-1002"
    yield {"observation": {"platform": "windows", "service_sid": sid, "peer_sid": sid}, "expect": "same_user"}
    yield {"observation": {"platform": "windows", "service_sid": sid, "peer_sid": other_sid}, "expect": "other_user"}
    yield {"observation": {"platform": "windows", "service_sid": sid, "peer_sid": None}, "expect": "unavailable"}
    yield {"observation": {"platform": "linux", "service_uid": 1000, "peer_uid": 1000}, "expect": "same_user"}
    yield {"observation": {"platform": "linux", "service_uid": 1000, "peer_uid": 0}, "expect": "other_user"}
    yield {"observation": {"platform": "linux", "service_uid": 1000, "peer_uid": None}, "expect": "unavailable"}
    yield {"observation": {"platform": "macos", "found_among_service_user_sockets": True}, "expect": "same_user"}
    yield {"observation": {"platform": "macos", "found_among_service_user_sockets": False}, "expect": "other_user"}
    yield {"observation": {"platform": "macos", "found_among_service_user_sockets": None}, "expect": "unavailable"}


def admission_document():
    return {
        "schema": "airk.split-fixture.i3-admission/1",
        "contract": CONTRACT,
        "generator": GENERATOR,
        "port": PORT,
        "limits": {"max_sessions": 16, "max_request_body_bytes": 65_536,
                   "max_response_bytes": 33_554_432, "max_admin_requests": 16,
                   "max_asset_name_bytes": 128, "max_operation_bytes": 64, "secret_text_chars": 43,
                   "max_confirm_text_bytes": 256, "max_reviews_per_session": 32},
        "conventions": ["Decision 20 browser admission is covered by local_trust_cases.json.",
                        "Legacy cookie values exercise cross-plane refusal only."],
        "paths": list(path_cases()),
        "cookies": list(cookie_cases()),
        "bearer_plane": list(bearer_plane_cases()),
        "peers": list(peer_cases()),
    }


def exchange_case(name, body, stored, expect, now=NOW):
    return {"name": name, "body": body, "stored": stored, "now_ms": now, "expect": expect}


def launch_document():
    accepted = {"outcome": "accepted"}
    invalid = {"outcome": "refused", "status": 401, "code": "admin_launch_code_invalid"}
    malformed = {"outcome": "refused", "status": 400, "code": "admin_malformed_request"}
    fresh = {"issued_at_ms": NOW - 1_000, "same_instance": True}
    body = json.dumps({"code": CODE})
    exchanges = [
        exchange_case("fresh_code_accepted", body, fresh, accepted),
        exchange_case("accepted_just_inside_60_s", body, {"issued_at_ms": NOW - 59_999, "same_instance": True},
                      accepted),
        exchange_case("expired_at_60_s", body, {"issued_at_ms": NOW - 60_000, "same_instance": True}, invalid),
        exchange_case("unknown_code", body, None, invalid),
        exchange_case("replay_after_consumption", body, None, invalid),
        exchange_case("code_of_previous_instance", body, {**fresh, "same_instance": False}, invalid),
        exchange_case("short_code", json.dumps({"code": CODE[:42]}), fresh, invalid),
        exchange_case("non_canonical_final_character", json.dumps({"code": "A" * 42 + "B"}), fresh, invalid),
        exchange_case("padded_code", json.dumps({"code": CODE + "="}), fresh, invalid),
        exchange_case("standard_base64_alphabet", json.dumps({"code": "+" + CODE[1:]}), fresh, invalid),
        exchange_case("empty_code", json.dumps({"code": ""}), None, invalid),
        exchange_case("unknown_field", json.dumps({"code": CODE, "cookie": COOKIE}), fresh, malformed),
        exchange_case("missing_code", "{}", fresh, malformed),
        exchange_case("code_not_a_string", json.dumps({"code": 5}), fresh, malformed),
        exchange_case("array_body", "[]", fresh, malformed),
        exchange_case("not_json", "c=" + CODE, fresh, malformed),
        exchange_case("body_over_1_kib", json.dumps({"code": CODE, "pad": "x" * 1024}), fresh,
                      {"outcome": "refused", "status": 413, "code": "admin_request_too_large"}),
    ]
    # H1 fixtures required by the review: forged browser headers from another
    # local user's process, the same user, an unavailable observer, and a
    # foreign peer holding a valid cookie and token.
    forged = exchange_request(peer="other_user")
    admission = [
        case("forged_headers_from_foreign_peer", forged, PEER_REFUSED),
        case("same_user_peer_accepted", exchange_request(), admit(EXCHANGE)),
        case("peer_observer_unavailable", exchange_request(peer="unavailable"), PEER_REFUSED),
        case("foreign_peer_with_valid_cookie_and_token", api("/admin/api/v1/call/service.stop", peer="other_user"),
             PEER_REFUSED, session=LIVE),
    ]
    return {
        "schema": "airk.split-fixture.i3-launch-exchange/1",
        "contract": CONTRACT,
        "generator": GENERATOR,
        "launch_url": {"port": PORT, "code": CODE, "url": "http://127.0.0.1:57421/admin/launch#c=" + CODE},
        "exchanges": exchanges,
        "admission": admission,
        "responses": [{"name": "exchange_result", "json": {"csrf": CSRF, "idle_expires_in_ms": 1_800_000,
                                                           "absolute_expires_in_ms": 43_200_000,
                                                           "service_instance": INSTANCE}}],
        "invalid_responses": [
            {"name": "unknown_field", "json": {"csrf": CSRF, "idle_expires_in_ms": 1, "absolute_expires_in_ms": 1,
                                               "service_instance": INSTANCE, "cookie": COOKIE}},
            {"name": "missing_csrf", "json": {"idle_expires_in_ms": 1, "absolute_expires_in_ms": 1,
                                              "service_instance": INSTANCE}},
        ],
        "rejected_responses": [
            {"name": "short_csrf", "reason": "exchange_csrf",
             "json": {"csrf": CSRF[:40], "idle_expires_in_ms": 1, "absolute_expires_in_ms": 1,
                      "service_instance": INSTANCE}},
            {"name": "uppercase_instance", "reason": "exchange_service_instance",
             "json": {"csrf": CSRF, "idle_expires_in_ms": 1, "absolute_expires_in_ms": 1,
                      "service_instance": INSTANCE.upper()}},
        ],
    }


CSP = ("default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; "
       "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; "
       "require-trusted-types-for 'script'; trusted-types 'none'")
PERMISSIONS = ("accelerometer=(), autoplay=(), camera=(), display-capture=(), geolocation=(), gyroscope=(), "
               "magnetometer=(), microphone=(), midi=(), payment=(), publickey-credentials-get=(), "
               "screen-wake-lock=(), serial=(), usb=(), xr-spatial-tracking=()")


def headers_document():
    security = [["content-security-policy", CSP], ["x-content-type-options", "nosniff"],
                ["referrer-policy", "no-referrer"], ["x-frame-options", "DENY"],
                ["cross-origin-opener-policy", "same-origin"], ["cross-origin-resource-policy", "same-origin"],
                ["permissions-policy", PERMISSIONS]]
    no_store = [["cache-control", "no-store"]]
    return {
        "schema": "airk.split-fixture.i3-headers/1",
        "contract": CONTRACT,
        "generator": GENERATOR,
        "comparison": "Header sets are compared as sorted [name, value] pairs.",
        "kinds": {
            "api": security + no_store + [["content-type", "application/json"]],
            "shell": security + no_store + [["content-type", "text/html; charset=utf-8"]],
            "asset": security + [["cache-control", "private, max-age=31536000, immutable"]],
            "redirect": security + no_store + [["location", "/admin/"]],
        },
        "never_sent_prefixes": ["access-control-"],
        "never_sent_headers": ["set-cookie"],
        "redacted_request_headers": ["authorization", "cookie", "x-airk-csrf", "x-airk-workbench-page"],
        "bare_status_exceptions": [400, 431],
    }


CODES = [
    ("admin_host_refused", "forbidden", False), ("admin_origin_refused", "forbidden", False),
    ("admin_peer_refused", "forbidden", False),
    ("admin_preflight_refused", "forbidden", False), ("admin_bearer_refused", "unauthenticated", False),
    ("admin_session_invalid", "unauthenticated", False),
    ("admin_not_found", "not_found", False), ("admin_operation_unknown", "not_found", False),
    ("admin_method_not_allowed", "method_not_allowed", False), ("admin_upgrade_refused", "malformed", False),
    ("admin_malformed_request", "malformed", False), ("admin_request_too_large", "too_large", False),
    ("admin_stream_limit", "unavailable", True),
    ("admin_internal", "internal", False), ("not_yet_served", "unavailable", False),
    ("service_draining", "unavailable", True), ("upgrade_in_progress", "unavailable", True),
    ("cookie_on_bearer_plane", "forbidden", False),
    ("admin_review_unknown", "malformed", False), ("admin_review_capacity", "refused", False),
    ("admin_confirmation_mismatch", "malformed", False),
]
STATUS = {"malformed": 400, "unauthenticated": 401, "forbidden": 403, "not_found": 404, "method_not_allowed": 405,
          "refused": 409, "too_large": 413, "internal": 500, "unavailable": 503}


def success(operation, result, request=None, review=None):
    value = {"schema": "airk-admin/1", "ok": True, "operation": operation, "result": result}
    if request is not None:
        value["request"] = request
    if review is not None:
        value["review"] = review
    return value


def failure(code, klass, retryable, review=None, **extra):
    value = {"schema": "airk-admin/1", "ok": False,
             "error": {"code": code, "class": klass, "retryable": retryable, **extra}}
    if review is not None:
        value["review"] = review
    return value


def envelopes_document():
    nonce = "4e" * 16
    return {
        "schema": "airk.split-fixture.i3-envelopes/1",
        "contract": CONTRACT,
        "generator": GENERATOR,
        "envelope_schema": "airk-admin/1",
        "status_by_class": STATUS,
        "codes": [{"code": code, "class": klass, "status": STATUS[klass], "retryable": retryable}
                  for code, klass, retryable in CODES],
        "valid": [
            {"name": "read", "json": success("service.health", {"status": "health", "version": "elided"})},
            {"name": "accepted_mutation", "json": success("jobs.enqueue", {"job": None},
                                                          {"nonce": nonce, "state": "accepted"})},
            {"name": "unknown_outcome", "json": success("service.stop", None, {"nonce": nonce, "state": "unknown"})},
            {"name": "session_invalid", "json": failure("admin_session_invalid", "unauthenticated", False)},
            {"name": "draining", "json": failure("service_draining", "unavailable", True, retry_after_ms=500)},
            {"name": "upgrade_checkpoint", "json": failure("upgrade_in_progress", "unavailable", True)},
            {"name": "not_yet_served", "json": failure("not_yet_served", "unavailable", False)},
            {"name": "native_refusal", "json": failure("key_conflict", "refused", False,
                                                       native={"status": "failure", "code": "key_conflict"})},
            {"name": "native_busy_refusal", "json": failure("registry_busy", "refused", True, retry_after_ms=100)},
            # U98: a generate-mode draft names its review token; the request key stays in the session.
            {"name": "review_token", "json": success("catalog.index_setup_draft", {"draft": "elided"},
                                                     review="5f" * 16)},
            # The handle of a lost reply only looks up what became of that
            # change, never another apply or a new mutation key.
            {"name": "lost_mutation_without_handle", "json": failure(
                "service_request_outcome_unknown", "unavailable", False)},
            {"name": "lost_mutation_with_handle", "json": failure(
                "service_request_outcome_unknown", "unavailable", False, review="5f" * 16)},
            {"name": "native_unknown_with_handle", "json": failure(
                "catalog_metadata_saved_outcome_unknown", "unavailable", False, review="5f" * 16,
                native={"status": "failure", "code": "catalog_metadata_saved_outcome_unknown"})},
            {"name": "native_catalog_unknown_without_handle", "json": failure(
                "catalog_apply_outcome_unknown", "unavailable", False,
                native={"status": "catalog_outcome_unknown", "code": "catalog_apply_outcome_unknown"})},
            {"name": "recovery_custody_capacity", "json": failure("admin_review_capacity", "refused", False)},
        ],
        "invalid": [
            {"name": "success_unknown_field", "json": {**success("service.health", {}), "token": "x"}},
            {"name": "failure_unknown_error_field", "json": failure("admin_internal", "internal", False,
                                                                    message="x")},
            {"name": "unknown_class", "json": failure("admin_internal", "teapot", False)},
            {"name": "request_unknown_state", "json": success("jobs.enqueue", {}, {"nonce": nonce,
                                                                                   "state": "queued"})},
            {"name": "recovery_handle_not_string", "json": failure(
                "service_request_outcome_unknown", "unavailable", False, review=12)},
            {"name": "failure_cannot_claim_completed_progress", "json": {
                **failure("service_request_outcome_unknown", "unavailable", False, review="5f" * 16),
                "request": {"nonce": nonce, "state": "completed"}}},
            {"name": "neither_result_nor_error", "json": {"schema": "airk-admin/1", "ok": True,
                                                          "operation": "service.health"}},
        ],
        "rejected_after_decoding": [
            {"name": "wrong_schema", "reason": "envelope_schema",
             "json": {**success("service.health", {}), "schema": "airk-admin/2"}},
            {"name": "success_not_ok", "reason": "envelope_ok", "json": {**success("service.health", {}), "ok": False}},
            {"name": "failure_ok", "reason": "envelope_ok",
             "json": {**failure("admin_internal", "internal", False), "ok": True}},
            {"name": "bad_operation", "reason": "envelope_operation", "json": success("Service.Health", {})},
            {"name": "uppercase_nonce", "reason": "envelope_nonce",
             "json": success("jobs.enqueue", {}, {"nonce": nonce.upper(), "state": "accepted"})},
            {"name": "code_not_snake", "reason": "error_code", "json": failure("Admin-Internal", "internal", False)},
            {"name": "known_code_wrong_class", "reason": "error_class",
             "json": failure("admin_session_invalid", "forbidden", False)},
            {"name": "known_code_wrong_retryable", "reason": "error_retryable",
             "json": failure("admin_peer_refused", "forbidden", True)},
            {"name": "native_code_not_refused", "reason": "error_class",
             "json": failure("key_conflict", "internal", False)},
            {"name": "retry_after_not_retryable", "reason": "error_retry_after",
             "json": failure("key_conflict", "refused", False, retry_after_ms=10)},
            {"name": "uppercase_review", "reason": "envelope_review",
             "json": success("catalog.preview", {}, review=("5f" * 16).upper())},
            {"name": "uppercase_failure_review", "reason": "envelope_review",
             "json": failure("service_request_outcome_unknown", "unavailable", False,
                             review=("5f" * 16).upper())},
            {"name": "refusal_is_not_recovery", "reason": "envelope_recovery_review",
             "json": failure("key_conflict", "refused", False, review="5f" * 16)},
            {"name": "draining_is_not_recovery", "reason": "envelope_recovery_review",
             "json": failure("service_draining", "unavailable", True, review="5f" * 16)},
            {"name": "unknown_is_not_retryable", "reason": "error_retryable",
             "json": failure("service_request_outcome_unknown", "unavailable", True)},
            {"name": "unknown_is_not_known_no_effect_refusal", "reason": "error_class",
             "json": failure("catalog_apply_outcome_unknown", "refused", False)},
        ],
        # A code outside the first list never claims that an outcome is unknown.
        "unknown_codes": ["service_request_outcome_unknown", "admin_prepared_reply_unavailable",
                          "catalog_apply_outcome_unknown", "catalog_index_setup_outcome_unknown",
                          "catalog_metadata_saved_outcome_unknown"],
        "not_unknown_codes": ["admin_review_capacity", "source_change_jobs_pending", "registry_busy",
                              "not_yet_served", "future_outcome_unknown", "catalog_apply_outcome_unknown_extra"],
    }


ALL4 = ["pipe", "airkctl", "session", "admin"]
MGMT = ["pipe", "airkctl", "admin"]
# No page and no extension calls these: the Admin plane does not serve them.
RELAYED = ["pipe", "airkctl", "session"]
LOCAL = ["pipe", "airkctl"]


def row(operation, method, plane, surfaces, effect, idempotency, conformance, *, local_read=False):
    authorization = []
    if set(surfaces) & {"pipe", "airkctl", "session"}:
        authorization.append("owner_pipe")
    if "admin" in surfaces:
        authorization.append("admin_local_read" if local_read else "admin_local")
    value = {"operation": operation, "method": method, "plane": plane, "surfaces": surfaces,
             "authorization": authorization, "effect": effect, "idempotency": idempotency,
             "conformance": conformance}
    if operation in KEYS:
        mode, caller, key = KEYS[operation]
        value["request_key"] = {"mode": mode, **({"caller": caller} if caller else {}), "key": key}
    if operation in CONFIRM:
        value["confirmation"] = CONFIRM[operation]
    return value


# Request-identity placement (contracts §2.4, U98), read from the I1 method
# definitions in crates/airk-core/src/service.rs and the catalog request types.
# "generate": the service fills a fresh identity and returns a review token.
# "review": the browser names that token; the service fills the identity back.
# Only rows that the Admin plane serves have a rule: every other client fills its own.
KEYS = {
    "jobs.enqueue": ("generate", "caller", "key"),
    "recovery.plan_create": ("generate", "caller", "key"),
    "service.stop": ("generate", "caller", "key"),
    "service.restart": ("generate", "caller", "key"),
    "catalog.preview": ("generate", "request.caller", "request.key"),
    "catalog.index_setup_draft": ("generate", None, "selection.key"),
    "catalog.index_move_draft": ("generate", None, "selection.key"),
    "catalog.source_draft": ("generate", None, "selection.key"),
    "catalog.index_setup_measure": ("review", "draft.request.caller", "draft.request.key"),
    "catalog.policy_measure": ("review", "request.caller", "request.key"),
    "catalog.apply": ("review", "request.caller", "request.key"),
    "catalog.index_setup_apply": ("review", "draft.request.caller", "draft.request.key"),
    "catalog.receipt": ("review", "caller", "key"),
    "catalog.index_setup_receipt": ("review", "caller", "key"),
}
CONFIRM = {
    "catalog.apply": "catalog_target",
    "recovery.plan_execute": "plan_id",
    "storage.purge": "storage_target",
}


def operations():
    read_m, read_e = ["P3", "P5", "P8"], ["P3", "P5", "P6", "P7", "P8"]
    natural, keyed, digest = ["P2", "P3", "P5"], ["P1", "P2", "P3", "P5", "P9"], ["P2", "P3", "P5", "P9"]
    job = ["P1", "P2", "P3", "P4", "P5", "P9"]
    reads = [
        ("service.health", "Health", ALL4), ("service.resources", "Resources", LOCAL),
        ("service.workers", "Workers", LOCAL), ("service.login_startup_status", "LoginStartup.Status", MGMT),
        ("indexes.list", "Projects", RELAYED), ("indexes.inspect", "Inspection", RELAYED),
        ("indexes.progress", "Progress", ALL4), ("indexes.plan_registration", "PlanRegistration", LOCAL),
        # U103 added this read for the Explorer. Progress carries no watch state, so
        # the admin pages read it here too (contracts §4.3d).
        ("indexes.watch_state", "Watch", ALL4),
        ("indexes.prepare_configuration", "PrepareConfiguration", LOCAL), ("catalog.page", "CatalogPage", ALL4),
        ("catalog.detail", "CatalogDetail", RELAYED), ("catalog.preview", "CatalogPreview", MGMT),
        ("catalog.receipt", "CatalogReceipt", MGMT), ("catalog.index_setup_draft", "CatalogIndexSetupDraft", MGMT),
        # The storage of an index; approval and receipt are those of a setup.
        ("catalog.index_move_draft", "CatalogIndexMoveDraft", MGMT),
        # The size of the folders in a reviewed draft. It names that review.
        ("catalog.index_setup_measure", "CatalogIndexSetupMeasure", MGMT),
        # The same for a reviewed change of the exclusions of an index.
        ("catalog.policy_measure", "CatalogPolicyMeasure", MGMT),
        ("catalog.index_setup_receipt", "CatalogIndexSetupReceipt", MGMT),
        ("catalog.retirement_evidence", "CatalogIndexRetirementEvidence", LOCAL),
        ("catalog.policy_status", "CatalogPolicyStatus", ALL4), ("events.page", "Events", RELAYED),
        ("catalog.missing_exclusions", "CatalogMissingExclusions", MGMT),
        # Split completion (U97, U98): every catalog read the Index library uses.
        ("catalog.source_draft", "CatalogSourceMutationDraft", MGMT),
        ("catalog.source_observation", "CatalogSourceChangeObservation", LOCAL),
        ("jobs.get", "Job", ALL4), ("requests.list", "ClientRequestList", LOCAL),
        ("requests.receipt", "RequestReceipt", LOCAL), ("recovery.plan", "Plan", MGMT),
        ("recovery.plan_items", "PlanItems", LOCAL), ("storage.inventory", "StorageInventory", MGMT),
        ("storage.purge_plan", "StoragePurgePlan", MGMT),
        # M24: the Browse dialog of the path fields (folders only, never files).
        ("files.browse", "FolderBrowse", MGMT),
        ("logs.recent", "Logs", ALL4), ("logs.project_recent", "ScopedLogs", LOCAL),
        ("logs.export", "LogsExport", MGMT),
        # The local HTTPS MCP endpoint an agent is pointed at (no credential).
        ("agents.endpoint", "AgentEndpoint", MGMT),
        # Back to Rust question 30 (A14): the agent assistance settings, read by the Admin Settings page.
        ("agents.settings", "AgentSettings", MGMT),
        # Local trust plan B: the connection reads (agents.connection, .ownership,
        # .verify) were removed with the credential.
        # Local trust plan C: https.trust_status and https.rotation_status were
        # removed with the loopback issuer.
        ("indexes.resolve", "ResolveProject", RELAYED),
    ]
    for operation, method, surfaces in reads:
        yield row(operation, method, "management", surfaces, "read", "read", read_m)
    yield row("evidence.native_read_scoped", "NativeReadScoped", "evidence",
              RELAYED, "read", "read", read_e)
    yield row("indexes.status", "IndexStatus", "management", ["admin"],
              "read", "read", read_m, local_read=True)
    # The signed-in browser reads as the owner: no other loopback route may name a base.
    for operation, method in (("evidence.read", "EvidenceRead"), ("evidence.locations", "LocationTree")):
        yield row(operation, method, "evidence", ["admin"], "read", "read", read_e, local_read=True)
    yield row("airk.search-expression/1", "SearchExpression", "evidence", ["admin"],
              "read", "read", read_e, local_read=True)
    # Personal skills belong to the signed-in browser: no pipe, session or program route has them.
    for operation, method in (("skills.list", "SkillsList"), ("skills.preview", "SkillsPreview"),
                              ("skills.compare", "SkillsCompare")):
        yield row(operation, method, "management", ["admin"], "read", "read", read_m, local_read=True)
    yield row("skills.apply", "SkillsApply", "management", ["admin"], "mutation", "operation_digest", digest)
    # Agent setup shares the same browser authority as personal skills.
    for operation, method in (("agents.status", "AgentsStatus"), ("agents.config", "AgentsConfig"),
                              ("agents.test", "AgentsTest"), ("agents.preview", "AgentsPreview"),
                              ("service.startup", "Startup")):
        yield row(operation, method, "management", ["admin"], "read", "read", read_m, local_read=True)
    for operation, method in (("agents.apply", "AgentsApply"), ("service.startup_set", "StartupSet")):
        yield row(operation, method, "management", ["admin"], "mutation", "operation_digest", digest)
    # The counts of agent calls (Decision 191): the signed-in owner and nobody else.
    yield row("usage.read", "AgentUsage", "management", ["admin"], "read", "read", read_m, local_read=True)
    management_operations = [
        ("indexes.prepare_storage", "PrepareStorage", LOCAL, "mutation", "natural", natural),
        ("indexes.register", "Register", LOCAL, "mutation", "natural", natural),
        ("indexes.configure", "ConfigureProject", LOCAL, "mutation", "request_key", keyed),
        # U103: the Explorer's everyday index and job actions.
        ("indexes.watch", "ConfigureWatch", ALL4, "mutation", "natural", natural),
        ("indexes.pause", "Pause", ALL4, "mutation", "natural", natural),
        ("jobs.enqueue", "Enqueue", ALL4, "mutation", "request_key", job),
        ("jobs.cancel", "Cancel", ALL4, "mutation", "natural", ["P2", "P3", "P4", "P5"]),
        ("requests.prepare", "ClientRequestPrepare", LOCAL, "mutation", "request_key", keyed),
        ("requests.submit", "ClientRequestSubmit", LOCAL, "mutation", "request_key", keyed),
        ("requests.forget", "ClientRequestForget", LOCAL, "mutation", "natural", natural),
        ("catalog.apply", "CatalogApply", MGMT, "destructive", "operation_digest", digest),
        ("catalog.index_setup_apply", "CatalogIndexSetupApply", MGMT, "mutation", "operation_digest", digest),
        ("recovery.plan_create", "PlanCreate", MGMT, "mutation", "request_key", keyed),
        ("recovery.plan_execute", "PlanExecute", MGMT, "destructive", "operation_digest", digest),
        ("recovery.plan_cancel", "PlanCancel", LOCAL, "mutation", "natural", natural),
        ("storage.purge", "StoragePurge", MGMT, "destructive", "operation_digest", digest),
        ("service.configure_resources", "ConfigureResources", LOCAL, "mutation", "natural", natural),
        ("service.stop", "Lifecycle.Stop", MGMT, "mutation", "request_key", keyed),
        # Admin Restart (plan §7.3, P0 decision): the handler restarts through the OS login
        # manager when login startup is registered; otherwise it refuses with guidance.
        ("service.restart", "Lifecycle.Restart", MGMT, "mutation", "request_key", keyed),
        ("service.abandon_lifecycle", "AbandonLifecycle", LOCAL, "mutation", "natural", natural),
        ("service.login_startup_install", "LoginStartup.Install", MGMT, "mutation", "natural", natural),
        ("service.login_startup_uninstall", "LoginStartup.Uninstall", MGMT, "mutation", "natural", natural),
        ("service.record_client_error", "RecordClientError", RELAYED, "mutation", "natural", natural),
        ("scope.defaults", "WorkspaceScopeDefaults", MGMT, "read", "read", read_m),
        ("scope.default", "WorkspaceScopeDefault", MGMT, "mutation", "natural", natural),
        # Question 30 (A14): change or restore agent assistance settings against the revision read.
        ("agents.settings_apply", "AgentSettingsApply", MGMT, "mutation", "natural", natural),
        # Local trust plan B: agents.revoke and agents.connection_defaults were
        # removed with the credential and the open connection's stored defaults.
    ]
    for operation, method, surfaces, effect, idempotency, conformance in management_operations:
        yield row(operation, method, "management", surfaces, effect, idempotency, conformance)


NEVER = [
    {"item": "bearer_credentials", "methods": [],
     "reason": "Bearer tokens and credential files never leave the owner plane."},
    {"item": "connection_grants", "methods": ["Connect", "ConnectScoped"], "reason": "Raw ConnectionGrant."},
    {"item": "upgrade_checkpoints", "methods": ["PrepareUpgradeCheckpoint", "ObserveUpgradeCheckpoint",
                                                "UpgradeRecoveryProbe", "ReleaseUpgradeAdmission"],
     "reason": "Upgrade checkpoints are installer-class owner-pipe operations."},
    {"item": "admin_launch_code", "methods": ["AdminLaunchCode"], "reason": "Decision 20 retired A1 on every plane."},
    {"item": "admin_session_revocation", "methods": ["AdminEndSessions"],
     "reason": "Ending every admin session after a suspected leak is an owner-pipe method (L4)."},
    {"item": "window_leases", "methods": ["WindowOpen", "WindowRenew", "WindowClose"],
     "reason": "W1-W3 use the private window lease."},
    {"item": "uninstall_and_setup_role", "methods": [], "reason": "Installer and setup role only."},
    {"item": "raw_relay", "methods": [], "reason": "`airk service rpc` is an owner-pipe raw relay."},
]


def invalid_tables():
    good = row("service.stop", "Lifecycle.Stop", "management", MGMT, "mutation", "request_key",
               ["P1", "P2", "P3", "P5", "P9"])
    read = row("service.health", "Health", "management", ALL4, "read", "read", ["P3", "P5", "P8"])

    def bad(name, reason, *rows):
        return {"name": name, "reason": reason, "rows": list(rows)}

    yield bad("duplicate_operation", "operation_duplicate", good, good)
    yield bad("operation_not_dotted", "operation_id", {**good, "operation": "stop"})
    yield bad("operation_uppercase", "operation_id", {**good, "operation": "Service.Stop"})
    yield bad("method_empty", "method_empty", {**good, "method": ""})
    yield bad("no_surface", "surfaces", {**good, "surfaces": []})
    yield bad("surface_twice", "surfaces", {**good, "surfaces": ["pipe", "pipe", "airkctl", "admin"]})
    yield bad("authorization_twice", "duplicate_entry",
              {**good, "authorization": ["owner_pipe", "owner_pipe", "admin_local"]})
    yield bad("admin_without_csrf_rule", "authorization_admin", {**good, "authorization": ["owner_pipe"]})
    yield bad("csrf_rule_without_admin", "authorization_admin", {**good, "surfaces": ["pipe", "airkctl"]})
    yield bad("local_read_on_mutation", "authorization_admin_local_read",
              {**good, "authorization": ["owner_pipe", "admin_local_read"]})
    yield bad("two_local_authorization_rules", "authorization_admin",
              {**read, "authorization": ["owner_pipe", "admin_local_read", "admin_local"]})
    yield bad("pipe_without_owner_rule", "authorization_owner_pipe", {**good, "authorization": ["admin_local"]})
    yield bad("read_with_request_key", "effect_idempotency", {**read, "idempotency": "request_key"})
    yield bad("mutation_with_read_idempotency", "effect_idempotency", {**good, "idempotency": "read"})
    yield bad("destructive_without_digest", "effect_idempotency", {**good, "effect": "destructive"})
    yield bad("missing_p5", "conformance_missing", {**read, "conformance": ["P3", "P8"]})
    yield bad("mutation_without_p2", "conformance_missing", {**good, "conformance": ["P1", "P3", "P5", "P9"]})
    yield bad("request_key_without_p1", "conformance_missing", {**good, "conformance": ["P2", "P3", "P5", "P9"]})
    yield bad("admin_read_without_p8", "conformance_missing", {**read, "conformance": ["P3", "P5"]})
    yield bad("evidence_read_without_p7", "conformance_missing",
              {**read, "plane": "evidence", "conformance": ["P3", "P5", "P6", "P8"]})
    yield bad("admin_launch_code_row", "never_over_http",
              {**good, "operation": "admin.launch_code", "method": "AdminLaunchCode"})
    yield bad("admin_action_of_never_method", "never_over_http",
              {**good, "operation": "agents.connect", "method": "Connect.Project"})
    keyed_rule = {"mode": "generate", "caller": "caller", "key": "key"}
    yield bad("key_path_uppercase", "request_key_path", {**good, "request_key": {**keyed_rule, "key": "Key"}})
    yield bad("key_path_empty_segment", "request_key_path",
              {**good, "request_key": {**keyed_rule, "caller": "request..caller"}})
    yield bad("key_path_too_deep", "request_key_path", {**good, "request_key": {**keyed_rule, "key": "a.b.c.d.e"}})
    digest_row = row("catalog.index_setup_apply", "CatalogIndexSetupApply", "management", MGMT, "mutation",
                     "operation_digest", ["P2", "P3", "P5", "P9"])
    yield bad("generate_on_digest_row", "request_key_mode",
              {**digest_row, "request_key": {"mode": "generate", "key": "draft.request.key"}})
    yield bad("review_on_keyed_mutation", "request_key_mode", {**good, "request_key": {**keyed_rule, "mode": "review"}})
    destructive = row("storage.purge", "StoragePurge", "management", MGMT, "destructive", "operation_digest",
                      ["P2", "P3", "P5", "P9"])
    yield bad("destructive_without_confirmation", "confirmation",
              {key: value for key, value in destructive.items() if key != "confirmation"})
    yield bad("confirmation_on_mutation", "confirmation", {**good, "confirmation": "plan_id"})


def operations_document():
    return {
        "schema": "airk.split-fixture.i3-operations/2",
        "contract": CONTRACT + "; split plan §7.3; contracts.md §2.2",
        "generator": GENERATOR,
        "status": "Reviewed table (C5, amended by U98 on 12 November 2026). admin_plane/CONTRACT.md lists the rows the service serves and the rows it refuses.",
        "enumerations": {"plane": ["management", "evidence"], "surface": ["pipe", "airkctl", "session", "admin"],
                         "authorization": ["owner_pipe", "window_lease", "admin_local", "admin_local_read"],
                         "effect": ["read", "mutation", "destructive"],
                         "idempotency": ["read", "request_key", "operation_digest", "natural"],
                         "conformance": ["P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "P9"],
                         "key_mode": ["generate", "review"],
                         "confirmation": ["catalog_target", "plan_id", "storage_target"]},
        "operations": list(operations()),
        "never_over_http": NEVER,
        "invalid_tables": list(invalid_tables()),
    }


DOCUMENTS = {
    "admission_cases.json": admission_document,
    "launch_exchange.json": launch_document,
    "headers.json": headers_document,
    "envelopes.json": envelopes_document,
    "admin_operations.json": operations_document,
}


def render(builder):
    return json.dumps(builder(), indent=1, ensure_ascii=True) + "\n"


def names(document):
    found = []
    for key in ("cases", "exchanges", "admission", "valid", "invalid", "rejected_after_decoding", "invalid_tables"):
        found.extend(entry["name"] for entry in document.get(key, []))
    found.extend(entry["operation"] for entry in document.get("operations", []))
    return found


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    stale = []
    for file_name, builder in DOCUMENTS.items():
        rendered = render(builder)
        listed = names(json.loads(rendered))
        if len(listed) != len(set(listed)):
            raise SystemExit(f"{file_name}: duplicate case names")
        output = HERE / file_name
        if args.check:
            current = output.read_text(encoding="utf-8") if output.exists() else ""
            if current != rendered:
                stale.append(file_name)
            continue
        output.write_bytes(rendered.encode("utf-8"))
        print(f"{len(listed)} named entries -> {output.name}")
    if stale:
        print(f"stale: {', '.join(stale)}; rerun without --check and review the diff", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
