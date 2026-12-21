# `airk_core::skill_catalog` contract

**Owner:** `airk-core`, because the `airk` client, the service and the MCP tools all read it and share only Core and Process.

## Purpose

The skills of one AIRK release, built into the program: names, descriptions, guides and package files. Every surface that lists, shows or installs a skill uses this one reader, so names, counts and texts cannot differ between them.

## Interface

| Item | Meaning |
|---|---|
| `catalog()` | The release and its skills in display order. The number of skills is the count to show. Parsed once |
| `SkillCatalog::skill(name)` | The skill with exactly this name. `skill_name_invalid` for text that is not a skill name, such as a path. `skill_name_unknown` for a name that this release does not have. Neither refusal repeats the input |
| `Skill` | Name, title, heading, recommended flag, summary, description, example, requirements, package files and guide |
| `SkillFile` | Path inside the package, size, SHA-256 and exact text |

Serializing the catalog or a skill gives the listing. It leaves out `guide` and the text of each file.

## Invariants

- The module only returns text that is built into the program. It opens no file, process or connection, accepts no path, and knows no client and no install location. Installing belongs to the client command.
- `release` is the version of the running program. The packages themselves name no version, so an unchanged skill keeps its bytes and digests from one release to the next.
- A guide is the complete procedure in one text. It needs no other file and no other skill. Release, name, requirements and guide together take at most 7,000 bytes as JSON. That leaves 1,192 bytes for the envelope of a Help reply at the default budget of 8,192 bytes.
- A package contains `SKILL.md` and Markdown files in `references/`. The only links go from `SKILL.md` to these files, and a guide has none. No file is executable. There are no scripts and no dependencies.
- Texts have LF line endings. They are embedded as JSON strings, so the line endings of a checkout do not change them or their digests.

## Generated files

`release/` is generated from the top-level [`skills/`](../../../../skills/README.md) folder, which is the only place to edit. `catalog.json` is embedded. `packages/` holds the same files for review and manual copying. The generator and its checks are test code in this module. `skill_release_matches_its_sources` compares the complete set of files and their text, and with `AIRK_WRITE_SKILL_CATALOG=1` it first writes them and deletes files that are no longer generated.

One `withheld` entry in the source holds a skill back. The tests compare all maintained skills with the design, and the shipped ones with that list less those held back.

The schema `airk.skills.catalog/1` is internal to one program version. It is not a wire or stored format.
