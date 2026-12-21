# SPDX-License-Identifier: Apache-2.0
"""Setup helpers that several qualification scripts load; this file runs nothing.

The upgrade journey that lived here needed a runtime from before the service and
CLI pair, and carried its indexes over. AIRK 1.10 replaces 1.9 without reading its
store, so `scripts/upgrade-rehearsal` checks that replacement instead.
"""
import json
from pathlib import Path
import uuid


def isolated_git_environment(owner):
    """Explicit empty global rules for this fictional corpus; local rules remain.

    Only native child environments receive these paths. No user configuration
    or process-wide environment is modified.
    """
    root = Path(owner) / "fixture-git-config"
    root.mkdir(mode=0o700, exist_ok=True)
    if root.is_symlink() or getattr(root.lstat(),"st_file_attributes",0) & 0x400:
        raise RuntimeError("Redirected fictional Git configuration root")
    excludes, config = root / "global-excludes", root / "gitconfig"
    text = "[core]\n\texcludesFile = " + json.dumps(excludes.absolute().as_posix(),ensure_ascii=False) + "\n"
    for path, content in ((excludes,b""),(config,text.encode("utf-8"))):
        if path.exists() or path.is_symlink():
            metadata = path.lstat()
            if (not path.is_file() or path.is_symlink() or getattr(metadata,"st_file_attributes",0) & 0x400
                    or metadata.st_nlink != 1 or metadata.st_size != len(content) or path.read_bytes() != content):
                raise RuntimeError("Fictional Git configuration changed; preserve existing bytes")
        else:
            with path.open("xb") as output:
                output.write(content)
            path.chmod(0o600)
    home = root / "xdg"
    home.mkdir(mode=0o700, exist_ok=True)
    if home.is_symlink() or getattr(home.lstat(),"st_file_attributes",0) & 0x400:
        raise RuntimeError("Redirected fictional Git configuration home")
    return {"GIT_CONFIG_GLOBAL":str(config.resolve()),"GIT_CONFIG_NOSYSTEM":"1","XDG_CONFIG_HOME":str(home.resolve())}


def reviewed_fixture(rpc, source, data, collection="upgrade", *, persistent_grant=True):
    """Set up one fictional index and a group that holds it.

    `persistent_grant` selects the predecessor form: a runtime before 1.10
    creates its project, membership and grant as separate operations. A current
    pair creates the group with its complete rule and needs no grant.
    """
    def key():
        epoch = rpc("request_epoch")
        return {"namespace": epoch["namespace"], "epoch": epoch["epoch"], "nonce": uuid.uuid4().hex}
    context_key = uuid.uuid4().hex + uuid.uuid4().hex
    descriptor = rpc({"catalog_host_context": {"key": context_key, "expected_catalog_revision": None}})["descriptor"]
    selection = {"key": key(), "expected_catalog_revision": descriptor["catalog_revision"],
                 "name": "Previous-version upgrade fixture", "primary_root": str(source),
                 "data_root": str(data), "collection": collection, "additional_roots": [], "setup_watch": False}
    review = rpc({"catalog_index_setup_draft": {"selection": selection}})
    if not isinstance(review.get("draft"), dict):
        raise RuntimeError("Reviewed predecessor fixture draft was refused: " + json.dumps(review))
    setup = rpc({"catalog_index_setup_apply": {"draft": review["draft"]}})
    if setup.get("status") != "catalog_index_setup_applied" or setup["receipt"]["stage"] != "ready":
        raise RuntimeError("Reviewed predecessor fixture setup did not reach ready: " + json.dumps(setup))
    receipt = setup["receipt"]
    revision, index, project = receipt["catalog_revision"], receipt["index_id"], "prj_" + uuid.uuid4().hex
    def apply(operation):
        nonlocal revision
        request = {"caller": uuid.uuid4().hex, "key": key(), "expected_catalog_revision": revision, "operation": operation}
        preview = rpc({"catalog_preview": {"request": request}})
        response = rpc({"catalog_apply": {"request": request, "preview_digest": preview["preview_digest"]}})
        if response.get("status") != "catalog_applied":
            raise RuntimeError("Reviewed predecessor metadata was not applied: " + json.dumps(response))
        revision = response["receipt"]["catalog_revision"]
    source_id = receipt["source_ids"][0]
    if persistent_grant:
        apply({"operation": "create_project", "id": project, "name": "Upgrade fixture Project"})
        apply({"operation": "set_membership", "membership": {"project_id": project, "index_id": index, "revision": 1,
               "scope": [{"source_root_id": source_id, "kind": "subtree", "path": ""}]},
               "expected_scope_revision": 1, "expected_membership_revision": None})
    else:
        apply({"operation": "create_group", "id": project, "name": "Fixture group " + collection,
               "rules": [{"at": {"index_id": index, "source_root_id": source_id, "path": ""}, "mode": "subtree"}]})
    descriptor = rpc({"catalog_host_context": {"key": context_key, "expected_catalog_revision": revision}})["descriptor"]
    selected = {"schema": 1, "context_key": context_key, "namespace": descriptor["namespace"],
        "expected_catalog_revision": revision, "index_id": index, "project_ids": [project]}
    if persistent_grant:
        grant = rpc({"catalog_grant_draft": {"context_key": context_key, "selection": {"key": key(),
            "expected_catalog_revision": revision, "project_ids": [project], "index_ids": [index]}}})["draft"]
        granted = rpc({"catalog_apply": {"request": grant["request"], "preview_digest": grant["preview_digest"]}})
        if granted.get("status") != "catalog_applied":
            raise RuntimeError("Reviewed predecessor grant was not applied: " + json.dumps(granted))
        selected.update(expected_catalog_revision=granted["receipt"]["catalog_revision"],
                        grant_id=grant["request"]["operation"]["grant"]["id"], expected_grant_revision=1)
    detail = rpc({"catalog_detail": {"entity": {"kind": "index", "id": index}, "expected_catalog_revision": selected["expected_catalog_revision"]}})["detail"]
    registration = detail["item"]["value"]["backing"]
    if (not Path(registration["root"]).samefile(source) or not Path(registration["data_root"]).samefile(data)
            or registration["collection"] != collection):
        raise RuntimeError("Reviewed predecessor setup returned a different fictional registration")
    return registration, selected
