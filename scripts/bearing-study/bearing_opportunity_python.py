# SPDX-License-Identifier: Apache-2.0
"""Resolve a restricted, static subset of Python references for phase 1."""
import ast
from collections import Counter, defaultdict
from dataclasses import dataclass


FUNCTIONS = (ast.FunctionDef, ast.AsyncFunctionDef)
DECLARATIONS = (*FUNCTIONS, ast.ClassDef)
SOURCE_PREFIX = "clients/python/src/"


def parse(text):
    try:
        return ast.parse(text)
    except (ValueError, SyntaxError):
        return None


def module_name(path):
    if not path.startswith(SOURCE_PREFIX):
        return None
    parts = path.removeprefix(SOURCE_PREFIX).removesuffix(".py").split("/")
    if parts[-1] == "__init__":
        parts.pop()
    return ".".join(parts) if parts and all(p.isidentifier() for p in parts) else None


def declarations(nodes, prefix=()):
    for node in nodes:
        if isinstance(node, DECLARATIONS):
            identity = (*prefix, node.name)
            yield identity, node
            if isinstance(node, ast.ClassDef):
                yield from declarations(node.body, identity)
        if isinstance(node, (ast.Assign, ast.AnnAssign)):
            targets = node.targets if isinstance(node, ast.Assign) else [node.target]
            for target in targets:
                if isinstance(target, ast.Name):
                    yield (*prefix, target.id), node


def symbol_body(node):
    if isinstance(node, ast.ClassDef):
        # A method change belongs to the method. Ignore nested declarations when comparing the class itself.
        node = ast.ClassDef(name=node.name, bases=node.bases, keywords=node.keywords,
                            body=[n for n in node.body if not isinstance(n, DECLARATIONS)],
                            decorator_list=node.decorator_list, type_params=node.type_params)
    return ast.dump(node)


def import_bindings(nodes, package=None):
    aliases = defaultdict(list)
    for node in nodes:
        if isinstance(node, ast.Import):
            for item in node.names:
                bound = item.asname or item.name.partition(".")[0]
                aliases[bound].append(item.name if item.asname else bound)
        elif isinstance(node, ast.ImportFrom):
            if node.level:
                if package is None or node.level > len(package):
                    continue
                root = ".".join(package[:len(package) - node.level + 1])
                origin = ".".join(filter(None, (root, node.module)))
            else:
                origin = node.module
            for item in node.names:
                aliases[item.asname or item.name].append(f"{origin}.{item.name}")
    return aliases


def stores(nodes):
    return Counter(
        node.id if isinstance(node, ast.Name) else node.arg if isinstance(node, ast.arg) else node.name
        for root in nodes for node in ast.walk(root)
        if (isinstance(node, ast.Name) and isinstance(node.ctx, (ast.Store, ast.Del)))
        or isinstance(node, (ast.arg, *DECLARATIONS))
    )


@dataclass
class Module:
    symbols: dict
    aliases: dict
    unsafe: set


def changed_declarations(tree, old_text):
    before = parse(old_text)
    if before is None:
        return set()
    previous = defaultdict(list)
    current = defaultdict(list)
    for identity, node in declarations(before.body):
        previous[identity].append(node)
    for identity, node in declarations(tree.body):
        current[identity].append(node)
    return {
        identity for identity, nodes in current.items() if len(nodes) == 1
        and (not previous[identity] or (len(previous[identity]) == 1
             and symbol_body(previous[identity][0]) != symbol_body(nodes[0])))
    }


def packages(files, base):
    modules = defaultdict(list)
    changed = set()
    for path, text in files.items():
        name = module_name(path) if path.endswith(".py") else None
        tree = parse(text) if name else None
        if tree is None:
            continue
        symbols = defaultdict(list)
        for identity, node in declarations(tree.body):
            symbols[identity].append(node)
        if base.get(path) != text:
            changed.update((name, identity) for identity in changed_declarations(tree, base.get(path, "")))
        package = name.split(".") if path.endswith("/__init__.py") else name.split(".")[:-1]
        # A rebinding, conditional import or dynamic module attribute makes a static join uncertain.
        excluded = set(stores(tree.body))
        for root in tree.body:
            if not isinstance(root, (ast.Import, ast.ImportFrom)):
                for node in ast.walk(root):
                    excluded.update(import_bindings([node], package))
        modules[name].append(Module(dict(symbols), import_bindings(tree.body, package), excluded))
    return modules, changed


def resolve(segments, modules, visited=()):
    if segments in visited:
        return None
    for end in range(len(segments), 0, -1):
        name = ".".join(segments[:end])
        if name not in modules:
            continue
        entries = modules[name]
        if len(entries) != 1:
            return None
        module = entries[0]
        suffix = segments[end:]
        if not suffix:
            return None
        alias = module.aliases.get(suffix[0], ())
        nodes = module.symbols.get(suffix, ())
        if len(nodes) == 1 and not alias and "*" not in module.aliases:
            return name, suffix, nodes[0]
        if len(alias) == 1 and suffix[0] not in module.unsafe and "*" not in module.aliases:
            return resolve((*alias[0].split("."), *suffix[1:]), modules, (*visited, segments))
        return None
    return None


def expression_parts(node):
    if isinstance(node, ast.Name):
        return (node.id,)
    if isinstance(node, ast.Attribute):
        base = expression_parts(node.value)
        if base:
            return (*base, node.attr)
    return ()


def test_nodes(tree, parts):
    if len(parts) == 1 and parts[0].startswith("test"):
        return [n for n in tree.body if isinstance(n, FUNCTIONS) and n.name == parts[0]]
    if len(parts) == 2 and parts[0].startswith("Test") and parts[1].startswith("test"):
        classes = [n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == parts[0]]
        if len(classes) == 1 and not classes[0].bases:
            return [n for n in classes[0].body if isinstance(n, FUNCTIONS) and n.name == parts[1]]
    return []


def test_witnesses(tree, test, modules, changed, local_changes):
    global_aliases = import_bindings(tree.body)
    local_aliases = import_bindings(test.body)
    if "*" in global_aliases or "*" in local_aliases:
        return
    outer_stores, local_stores = stores(tree.body), stores([test])
    nested_imports = {
        key for node in ast.walk(test) if node not in test.body
        for key in import_bindings([node])
    }
    conditional_global = {
        key for node in tree.body if not isinstance(node, (ast.Import, ast.ImportFrom, *DECLARATIONS))
        for child in ast.walk(node) for key in import_bindings([child])
    }
    receivers = {}
    local_symbols = defaultdict(list)
    for identity, node in declarations(tree.body):
        if len(identity) == 1:
            local_symbols[identity].append(node)

    def lookup(expr):
        parts = expression_parts(expr)
        if not parts:
            return None
        head, *tail = parts
        if head in nested_imports:
            return None
        if head in receivers:
            if not tail:
                return None
            name, identity = receivers[head]
            target = (*name.split("."), *identity, *tail)
        else:
            options = local_aliases.get(head)
            if options is None:
                if head in outer_stores or head in conditional_global:
                    return None
                options = global_aliases.get(head, ())
            if len(options) != 1 or local_stores[head]:
                return None
            target = (*options[0].split("."), *tail)
        return resolve(target, modules)

    def visit(node):
        if isinstance(node, (*DECLARATIONS, ast.Lambda, ast.ListComp, ast.SetComp, ast.DictComp, ast.GeneratorExp)):
            return
        if isinstance(node, (ast.Attribute, ast.Name)) and isinstance(node.ctx, ast.Load):
            found = lookup(node)
            if found and found[:2] in changed:
                yield node.lineno
            elif isinstance(node, ast.Name) and (identity := (node.id,)) in local_changes:
                name = node.id
                if (len(local_symbols[identity]) == 1 and outer_stores[name] == 1 and not local_stores[name]
                        and name not in global_aliases and name not in local_aliases
                        and name not in conditional_global and name not in nested_imports):
                    yield node.lineno
        for child in ast.iter_child_nodes(node):
            yield from visit(child)

    for node in test.body:
        yield from visit(node)
        # Only a direct, preceding, unrebound local constructor gives a receiver type.
        if isinstance(node, (ast.Assign, ast.AnnAssign)) and isinstance(node.value, ast.Call):
            names = node.targets if isinstance(node, ast.Assign) else [node.target]
            found = lookup(node.value.func)
            if len(names) == 1 and isinstance(names[0], ast.Name) and found and isinstance(found[2], ast.ClassDef):
                name = names[0].id
                if local_stores[name] == 1 and name not in local_aliases and name not in nested_imports:
                    receivers[name] = found[:2]


def python_links(files, base, failures, selectors):
    modules, changed = packages(files, base)
    selected = {selector.partition("::")[0] for selector in selectors}
    witnesses = set()
    mapped = False
    for failure in failures:
        path, *qualifier = failure.split("::")
        if path not in selected or path not in files:
            continue
        tree = parse(files[path])
        if tree is None:
            continue
        nodes = test_nodes(tree, qualifier)
        if len(nodes) != 1:
            continue
        mapped = True
        local_changes = changed_declarations(tree, base.get(path, "")) if files[path] != base.get(path) else set()
        witnesses.update((path, line) for line in test_witnesses(tree, nodes[0], modules, changed, local_changes))
    return witnesses, "no_resolved_changed_reference" if mapped else "no_unique_test_definition"
