# Help qualification fixtures

`coverage.json` maps every public command, MCP tool and browser page to the
guide and the section that explain it. Edit it when an entry point or a guide
changes. Do not regenerate it from the Help catalog or the checker.

Run `python scripts/dev/check-workbench-help.py --check` from the repository.
The checker compares this file with the parser of `airk`, the names of the MCP
tools, the browser routes and the release Help manifest. The mapped guide must
name the command, the tool or the page. `gaps` holds an entry point that no
guide explains yet, with its owner and the reason. The checker prints each one,
and `--require-complete` refuses them.

`no-project.json` is the question of a person who has no folder yet. Its literal
question, guide, section and text are checked in the terminal, through MCP, on
the website and by the search of the browser. `ranking.json` holds the questions
whose guide must be among the first three answers.
