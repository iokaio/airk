<!-- SPDX-License-Identifier: Apache-2.0 -->
# AIRK appearance review

Compile the VS Code extension with `npm run compile --prefix packages/vscode`.
Run `node scripts/appearance-review/capture.mjs before temp/appearance` on
the baseline and use `after` after compiling the revised extension. The
output directory must already exist. The script creates eight PNGs per pass
and refuses to replace existing files.

The shared browser harness renders the extension's bundled Workbench and
Management HTML in an isolated Chromium profile. It supplies a fictional
payout project, catalog results and light and dark VS Code color tokens.
Each baseline pair shows the same renderer because those panels had no
appearance switch. The revised pass checks that each renderer received its
requested mode before capture. The captures cover the webview contents
without VS Code window chrome or a running AIRK Service.
