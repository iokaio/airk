// SPDX-License-Identifier: Apache-2.0
// Package the same PowerShell source that the native Windows installer embeds.
const fs = require('node:fs');
const path = require('node:path');
const source = path.resolve(__dirname, '../../../crates/airk-service/src/setup_role/predecessor_roster/legacy_shim.ps1');
const output = path.resolve(__dirname, '../out/legacyShimScript.js');
fs.writeFileSync(output, '// SPDX-License-Identifier: Apache-2.0\nexports.script = ' + JSON.stringify(fs.readFileSync(source, 'utf8')) + ';\n');
