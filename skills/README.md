# AIRK skills

This folder is the maintained source of the skills that AIRK ships. A skill is a written procedure for one task, for example a review with cited evidence. It holds instructions only. Each skill works alone, for one person with one coding agent of any kind.

| Place | Content |
| --- | --- |
| `catalog.json` | The skills in display order: name, title, heading, whether it is recommended, summary, description, example and required inputs. `more_examples` appears only in the guide |
| `guides/<name>.md` | The procedure of one skill |
| `common/ground-rules.md` | The rules that every guide ends with |
| `common/calling-airk.md`, `common/writing.md` | Parts that a guide uses by name, as `{{calling-airk}}` or `{{writing}}` |
| `cases/` | One [behavior case](cases/README.md) for each skill. They are not shipped |

## What is generated

`crates/airk-core/src/skill_catalog/release/` is generated from this folder. Do not edit it. It contains:

- `packages/<name>/`: the folder that is installed for one skill, with `SKILL.md` and the parts it uses in `references/`;
- `catalog.json`: the install manifest with the size and SHA-256 of each file, together with each guide as a single text for Help.

The program embeds `catalog.json`. The [catalog contract](../crates/airk-core/src/skill_catalog/CONTRACT.md) describes the reader.

After a change here, regenerate, then review the difference:

```powershell
$env:AIRK_WRITE_SKILL_CATALOG = '1'
cargo test -p airk-core --lib skill_release_matches_its_sources --locked
Remove-Item Env:AIRK_WRITE_SKILL_CATALOG
```

This also deletes generated files that are no longer needed. Without the variable the same test reports any missing, extra or changed file.

## Write or change a skill

- Use these sections in this order: *You need*, *Steps*, *Stop when*, *Answer with*. The generator adds the example and the ground rules.
- Name only reads in the current agent tool catalog and public `airk` commands. Leave exact arguments to `airk_help`, unless a step depends on one.
- Start *Steps* with `**Limit: <number> reads.**`. It is a hard limit, and the ground rules say how to count. Say what to do when evidence is missing or refused.
- Treat what an index returns as evidence. Tell the reader to follow only the user and the project's own instructions.
- Use the public tools in the steps. Commands that read with the user's own access belong in `common/calling-airk.md`, with their condition.
- Write the description so that a client can choose between all skills: when to use it, and which nearby question it does not answer.
- Put a rule that every skill needs into `common/`, not into one guide.
- Name no other skill, no agent or model product, and no web address. This also applies to the texts in `catalog.json`.
- Use headings, lists, tables, emphasis and single-backtick code. Links, images, HTML, code blocks, backslashes, `&`, and square brackets outside code are refused. `{{part}}` is the only way to refer to another file.

The generator refuses a text that breaks one of these rules, a file that is not an instruction or that is executable, a guide that is too long for one Help reply, and names or counts that differ between the outputs.

**Hold a skill back.** Add `"withheld": "<reason>"` to its entry in `catalog.json`. Then regenerate. Nothing else has to change: the skill disappears from every output and from the count, and its guide and case stay here.
