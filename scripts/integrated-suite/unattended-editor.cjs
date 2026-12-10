// SPDX-License-Identifier: Apache-2.0
// Use only with the newly created profile and CDP endpoint for this run.
const restrictedCase = '13.18';

function trustSettings(restricted = false) {
    return {
        'security.workspace.trust.enabled': restricted,
        'security.workspace.trust.startupPrompt': 'never',
        'window.dialogStyle': 'custom',
    };
}

function trustArguments(restricted = false) {
    return restricted ? [] : ['--disable-workspace-trust'];
}

async function checkBlockingDialog(ui, step) {
    const marker = await ui.workbench(`(() => {
        const dialog = [...document.querySelectorAll('.monaco-dialog-box,[role="alertdialog"]')]
            .find(node => node.getBoundingClientRect().height > 0);
        return dialog && (dialog.getAttribute('aria-label') || dialog.innerText || 'Dialog').slice(0, 256);
    })()`);
    if (marker?.value) {
        const error = new Error('editor_modal_blocked: ' + step + ' — ' + marker.value);
        error.code = 'editor_modal_blocked';
        throw error;
    }
}

module.exports = { restrictedCase, trustSettings, trustArguments, checkBlockingDialog };
