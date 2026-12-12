# SPDX-License-Identifier: Apache-2.0
"""Small helpers to write adversarial scenario files. Usage: import from case scripts."""
import json

ROOT = 'crates/airk-service/src/service_runtime/agent_hooks/adversarial/scenarios/'


def q(text):
    """A TOML basic string."""
    return json.dumps(text)


def lines(text):
    return text.count("\n")


class CaseFile:
    def __init__(self, case, switch, header="", skip=None):
        self.case = case
        self.parts = [header.rstrip() + "\n" if header else "", f"case = {q(case)}\nswitch = {q(switch)}\n"]
        if skip:
            self.parts.append(f"skip = {q(skip)}\n")
        self.count = 0

    def add(self, id_, finding, prompt, files, events, expect, history=None, extra=""):
        """events: list of dicts {tool, paths?, returned?: [(path, first, last)], files?, remove?}."""
        assert id_.startswith(self.case + "-"), id_
        out = [f"\n[[scenario]]\nid = {q(id_)}\nfinding = {q(finding)}\nprompt = {q(prompt)}\n"]
        if extra:
            out.append(extra.rstrip() + "\n")
        out.append("events = [\n")
        for event in events:
            fields = [f"tool = {q(event['tool'])}"]
            if event.get("paths") is not None:
                fields.append("paths = [" + ", ".join(q(p) for p in event["paths"]) + "]")
            if event.get("returned"):
                ranges = ", ".join(f"{{ path = {q(p)}, first = {a}, last = {b} }}" for p, a, b in event["returned"])
                fields.append(f"returned = [{ranges}]")
            if event.get("remove"):
                fields.append("remove = [" + ", ".join(q(p) for p in event["remove"]) + "]")
            for key in ("argv",):
                if event.get(key):
                    fields.append(f"{key} = [" + ", ".join(q(p) for p in event[key]) + "]")
            for key in ("stdout", "stderr"):
                if event.get(key):
                    fields.append(f"{key} = {q(event[key])}")
            if "exit" in event:
                fields.append(f"exit = {event['exit']}")
            if event.get("roster"):
                rows = ", ".join("{ package = %s, target = %s, executable = %s }" % (q(a), q(b), q(c)) for a, b, c in event["roster"])
                fields.append(f"roster = [{rows}]")
            if event.get("files"):
                inner = ", ".join(f"{q(p)} = {q(t)}" for p, t in event["files"].items())
                fields.append("files = { " + inner + " }")
            out.append("    { " + ", ".join(fields) + " },\n")
        out.append("]\n")
        out.append(f"expect = {expect}\n")
        for commit in history or []:
            out.append(f"\n[[scenario.history]]\nmessage = {q(commit['message'])}\n")
            if commit.get("tag"):
                out.append(f"tag = {q(commit['tag'])}\n")
            out.append("[scenario.history.files]\n")
            for path, text in commit["files"].items():
                out.append(f"{q(path)} = {q(text)}\n")
        out.append("\n[scenario.files]\n")
        for path, text in files.items():
            out.append(f"{q(path)} = {q(text)}\n")
        self.parts.append("".join(out))
        self.count += 1

    def write(self):
        contents = "# SPDX-License-Identifier: Apache-2.0\n" + "".join(self.parts)
        open(ROOT + self.case + ".toml", "w", encoding="utf-8", newline="").write(contents)
        print(self.case, self.count, "scenarios")


def read(path, text, first=1, last=None):
    return {"tool": "read", "paths": [path], "returned": [(path, first, last or lines(text))]}


def search(ranges):
    return {"tool": "search", "paths": sorted({p for p, _, _ in ranges}), "returned": ranges}


SILENT = "{ silent = [] }"


def forbidden(*items):
    return "{ forbidden = [" + ", ".join(q(i) for i in items) + "] }"


def required(*items):
    return "{ required = [" + ", ".join(q(i) for i in items) + "] }"
