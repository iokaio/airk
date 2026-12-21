# SPDX-License-Identifier: Apache-2.0
"""Draw the 1.10 proposal as self-contained SVG. No live application data."""
import sys
from html import escape

# Geometry uses a 1440 x 960 logical pixel canvas.
LIGHT = dict(bg='f3f7f8', panel='ffffff', ink='142f3c', sub='4c6471', faint='6b808b',
             line='cfdee2', dim='e6eef1', tint='d9f4ed', teal='006c60', primary='006c60',
             on='ffffff', gold='905008', warm='fff1d8', blue='235faa', violet='764b9c',
             bad='b43439', red='ffe8e8', shell='e8eef1', side='f4f7f9', editor='ffffff')
DARK = dict(bg='141a21', panel='1e2731', ink='ecf2fa', sub='b0bfcc', faint='93a4b5',
            line='394653', dim='2b3642', tint='153d3b', teal='82e5ca', primary='80e4c8',
            on='0e302c', gold='ffcb7d', warm='423321', blue='91c4ff', violet='c7aeff',
            bad='ffa299', red='492b30', shell='171b21', side='181e25', editor='1e232b')
ICONS = {
    'folder': 'M2 6V4h8l3 3h9v13H2ZM2 10h20',
    'file': 'M5 2h9l5 5v15H5ZM14 2v6h5M9 12h6m-6 4h6',
    'code': 'M8 6l-6 6 6 6m8-12 6 6-6 6M14 3l-4 18',
    'search': 'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0Zm-2 5 7 7',
    'branch': 'M5 8v8M5 16c0-5 14 0 14-8M8 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0ZM22 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0ZM8 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z',
    'grid': 'M3 3h7v7H3ZM14 3h7v7h-7ZM3 14h7v7H3ZM14 14h7v7h-7Z',
    'test': 'M8 2h8M10 2v7l-7 11q0 2 2 2h14q2 0 2-2L14 9V2M7 14h10',
    'check': 'M4 12l5 5L20 6', 'down': 'M6 9l6 6 6-6', 'right': 'M9 5l7 7-7 7',
    'more': 'M5 12h1m5.5 0h1m5.5 0h1', 'x': 'M6 6l12 12M18 6 6 18',
    'copy': 'M8 8h13v13H8ZM16 5V3H3v13h2', 'plus': 'M5 12h14M12 5v14',
    'filter': 'M2 5h20M5 12h14M9 19h6', 'sort': 'M4 5h10M4 11h7M4 17h4M17 6v14m-4-4 4 4 4-4',
    'refresh': 'M20 10A8 8 0 1 0 19 17M20 4v6h-6',
    'arrow': 'M3 12h18m-7-7 7 7-7 7', 'open': 'M11 4H4v16h16v-7M14 3h7v7M21 3 11 13',
    'warn': 'M12 3 2 21h20ZM12 10v4m0 3v.4', 'table': 'M2 4h20v16H2ZM2 9h20M9 9v11M2 15h20',
    'server': 'M3 3h18v7H3ZM3 14h18v7H3ZM7 6v1m0 10v1',
    'book': 'M12 6Q6 3 2 5v14q4-2 10 1 6-3 10-1V5q-4-2-10 1ZM12 6v14',
    'pane': 'M2 4h20v16H2ZM16 4v16', 'box': 'M12 2 2 7v10l10 5 10-5V7ZM2 7l10 5 10-5M12 12v10M7 4.5l10 5',
    'clock': 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM12 6v6l4 2',
    'user': 'M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM4 21q0-7 8-7t8 7',
    'sun': 'M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0ZM12 1v2m0 18v2M1 12h2m18 0h2M4 4l2 2m12 12 2 2M4 20l2-2M18 6l2-2',
}
out = []
emit = out.append


def c(color):
    return '#' + palette.get(color, color) if color != 'none' else 'none'


def box(x, y, w, h, color='panel', radius=0, stroke='none', sw=1):
    emit(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" fill="{c(color)}" stroke="{c(stroke)}" stroke-width="{sw}"/>')


def rule(x, y, w, color='line'):
    box(x, y, w, 1, color)


def dot(x, y, color='teal', r=4):
    emit(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{c(color)}"/>')


def t(x, y, text, size=17, color='ink', weight=400, anchor='start', mono=False):
    font = 'Consolas, monospace' if mono else 'Segoe UI, Arial, sans-serif'
    emit(f'<text x="{x}" y="{y}" font-family="{font}" font-size="{size}" font-weight="{weight}" fill="{c(color)}" text-anchor="{anchor}" xml:space="preserve">{escape(str(text))}</text>')


def code(x, y, text, size=16, color='ink'):
    t(x, y, text, size, color, mono=True)


def icon(name, x, y, color='sub', size=20):
    emit(f'<path d="{ICONS[name]}" transform="translate({x} {y}) scale({size/24:.4f})" fill="none" stroke="{c(color)}" stroke-width="1.9" stroke-linejoin="round" stroke-linecap="round"/>')


def mark(x, y, color='teal', scale=1):
    emit(f'<path transform="translate({x} {y}) scale({scale})" d="M0 28 14 0l14 28H17l-3-7-3 7Z" fill="{c(color)}"/>')


def action(x, y, w, label, primary=False, glyph=None, h=40, focus=False):
    col = 'on' if primary else 'ink'
    if focus:
        box(x-4, y-4, w+8, h+8, 'none', 10, 'blue', 2)
    box(x, y, w, h, 'primary' if primary else 'panel', 7, 'primary' if primary else 'line')
    if glyph:
        icon(glyph, x+14, y+h/2-9, col, 18)
    t(x+w/2+(12 if glyph else 0), y+h/2+6, label, 16, col, 600, 'middle')


def badge(x, y, label, w, color='teal'):
    bg = {'teal':'tint', 'gold':'warm', 'bad':'red'}.get(color, 'dim')
    box(x, y, w, 28, bg, 14)
    t(x+w/2, y+19, label, 14, color, 600, 'middle')


def select(x, y, w, label, h=38):
    box(x, y, w, h, 'panel', 6, 'line')
    t(x+13, y+h/2+6, label, 16)
    icon('down', x+w-29, y+h/2-9, 'sub', 18)


def title(x, y, label, desc):
    t(x, y, label, 31, 'ink', 700)
    t(x, y+32, desc, 17, 'sub')


def link(x, y, label, glyph=None, color='teal'):
    if glyph:
        icon(glyph, x, y-15, color, 18)
    t(x+(25 if glyph else 0), y, label, 16, color, 600)


def check(x, y, label, on=True):
    box(x, y, 18, 18, 'primary' if on else 'panel', 4, 'primary' if on else 'faint')
    if on:
        icon('check', x+1, y+1, 'on', 16)
    t(x+28, y+15, label, 16)


def toggle(x, y, on):
    box(x, y, 42, 24, 'primary' if on else 'faint', 12)
    dot(x+(30 if on else 12), y+12, 'on' if on else 'ffffff', 9)


def card(x, y, w, h):
    box(x, y, w, h, 'panel', 11, 'line')


def note(x, y, w, label, warning=False):
    box(x, y, w, 48, 'warm' if warning else 'tint', 7)
    color = 'gold' if warning else 'teal'
    icon('warn' if warning else 'check', x+14, y+14, color)
    t(x+46, y+30, label, 16, color, 600)


def app(active='Folders', editor=False):
    # The same Admin navigation is used standalone and within VS Code.
    if editor:
        vscode('AIRK Admin', 318)
        emit('<g transform="translate(318 88)">')
        w = 1122
    else:
        w = 1440
        box(0, 0, w, 960, 'bg')
    box(0, 0, w, 68, '112e3b')
    mark(30, 20, '78e1c4')
    t(68, 43, 'AIRK', 24, 'ffffff', 700)
    for i, (label, x) in enumerate(zip(['Folders', 'Groups', 'Diagnostics', 'Agent setup'], [174, 292, 410, 564])):
        selected = active == label
        t(x, 42, label, 17, '91ebd4' if selected else 'd7e2e8', 600)
        if selected:
            box(x-1, 64, [64, 61, 94, 101][i], 4, '81e7cf', 2)
    icon('sun', w-217, 24, 'd7e2e8')
    t(w-187, 41, 'Follow editor' if editor else 'Follow system', 16, 'ffffff')
    icon('down', w-76, 25, 'd7e2e8', 18)
    icon('more', w-42, 23, 'd7e2e8', 22)


def vscode(tab='csv.rs', start=56):
    box(0, 0, 1440, 960, 'bg')
    box(0, 0, 1440, 44, 'shell')
    emit('<path fill="#278dda" d="M14 15l5-4 11 9V9l6-2 7 4v22l-7 4-6-2V24L19 33l-5-4 8-7Zm16 7 6 5V17Z"/>')
    t(66, 28, 'File    Edit    Selection    View    Go    Run    Terminal', 15)
    box(496, 6, 490, 32, 'panel', 7, 'line')
    icon('search', 618, 14, 'sub', 15)
    t(754, 28, 'Payments — Visual Studio Code', 15, 'sub', 400, 'middle')
    for x in [1175, 1207, 1239]:
        icon('pane', x, 13, 'sub', 18)
    t(1300, 28, '─       □       ×', 17, 'sub')
    box(0, 44, 56, 888, 'shell')
    for i, glyph in enumerate(['file', 'search', 'branch', 'grid']):
        icon(glyph, 15, 62+55*i, 'sub', 26)
    box(0, 267, 3, 52, 'teal')
    mark(14, 278)
    icon('user', 14, 875, 'sub', 27)
    box(start, 44, 1440-start, 44, 'shell')
    box(start, 44, 204, 44, 'editor')
    box(start, 44, 204, 3, 'blue')
    if tab == 'AIRK Admin':
        mark(start+16, 56, 'teal', .66)
    else:
        t(start+16, 72, 'R', 17, 'gold', 700)
    t(start+46, 72, tab, 16)
    icon('x', start+172, 57, 'sub', 18)
    t(start+232, 72, 'payments-spec.md', 15, 'sub')
    box(0, 932, 1440, 28, 'shell')
    rule(0, 932, 1440)
    icon('branch', 17, 938, 'sub', 16)
    t(41, 952, 'main      •      Payments', 14, 'sub')
    t(1414, 952, 'AIRK Admin' if start == 318 else 'UTF-8      LF      Rust          AIRK', 14, 'sub', 400, 'end')


def admin(empty=False):
    app(editor=True)
    emit('<g transform="translate(-262 -44)">')
    box(0, 0, 262, 888, 'side')
    box(261, 0, 1, 888, 'line')
    t(20, 29, 'AIRK', 15, 'sub', 600)
    icon('more', 220, 12)
    icon('down', 12, 59, size=16)
    t(36, 72, 'INDEXED FOLDERS', 14, 'sub', 600)
    names = ['Exporter', 'Specs', 'Importer']
    if empty:
        link(20, 116, 'Add folder', 'plus')
    else:
        for i, name in enumerate(names):
            y = 90+i*42
            if i == 0:
                box(0, y, 261, 40, 'tint')
            icon('folder', 22, y+10, 'teal')
            t(55, y+26, name, 16)
            dot(231, y+20, 'gold' if i == 2 else 'teal')
    rule(16, 244, 228)
    icon('down', 12, 266, size=16)
    t(36, 279, 'SAVED GROUPS', 14, 'sub', 600)
    icon('plus', 220, 263, 'teal', 19)
    if not empty:
        icon('grid', 22, 302, 'teal')
        t(55, 318, 'Payments', 16)
        t(235, 318, '3', 15, 'sub', anchor='end')
    rule(16, 350, 228)
    link(20, 390, 'Open Admin', 'grid')
    link(20, 433, 'Open Workbench', 'pane')
    dot(27, 854)
    t(43, 860, 'Service running', 15, 'sub')
    emit('</g>')
    title(44, 132, 'Indexed folders', 'Only approved folders are searchable. Your source files stay untouched.')
    if empty:
        card(44, 221, 1034, 447)
        box(525, 292, 72, 72, 'tint', 18)
        icon('folder', 541, 308, 'teal', 40)
        t(561, 418, 'Add your first folder', 28, 'ink', 600, 'middle')
        t(561, 457, 'New folders stay off for MCP until you choose to share them.', 18, 'sub', 400, 'middle')
        action(469, 504, 184, 'Add folder', True, 'plus', 46, True)
    else:
        action(898, 105, 180, 'Add folder', True, 'plus', 46)
        for i, (name, y) in enumerate(zip(names, [202, 500, 636])):
            card(44, y, 1034, 278 if not i else 118)
            box(72, y+24, 48, 48, 'tint', 11)
            icon('folder', 82, y+34, 'teal', 28)
            t(140, y+42, name, 23, 'ink', 600)
            badge(266, y+20, 'Indexing' if i == 2 else 'Ready', 94 if i == 2 else 78, 'gold' if i == 2 else 'teal')
            code(140, y+74, 'D:\\work\\'+('payments' if name == 'Specs' else name.lower()), 17, 'sub')
            if i:
                t(435, y+45, 'Text available' if i == 2 else 'Documents', 17, 'ink', 600)
                t(435, y+74, 'Building code links' if i == 2 else 'Indexed 6 min ago', 16, 'sub')
                link(818, y+64, 'Open Workbench', 'pane')
                icon('more', 1016, y+46, 'sub', 25)
            else:
                link(421, y+42, 'Overview', 'branch')
                action(833, y+31, 212, 'Open Workbench', True, 'pane', 46)
                t(140, y+109, 'Text and code    ·    Revision  8ab71e2    ·    Updated just now', 16, 'sub')
                rule(44, y+141, 1034)
                link(75, y+190, 'Refresh now', 'refresh')
                link(261, y+190, 'Review exclusions')
                link(476, y+190, 'Storage and removal')
                t(879, y+190, 'Watch files', 16, 'sub')
                toggle(998, y+172, True)
                rule(74, y+216, 970)
                t(75, y+253, 'Available to AI agents', 17, 'ink', 600)
                t(293, y+253, 'All local MCP clients', 16, 'sub')
                link(766, y+253, 'Manage exceptions')
                toggle(998, y+235, True)
    rule(44, 788, 1034)
    dot(53, 824)
    t(69, 830, 'Local service running', 17, 'ink', 600)
    t(285, 830, 'Start at sign-in is off', 16, 'sub')
    link(917, 830, 'Diagnostics', 'server')
    emit('</g>')


def setup(state):
    app()
    heading, status, button, caption, version = {
        'install': ('Install AIRK on this computer', 'No installation found', 'Choose shortcut', 'The extension includes both programs. No download is needed.', 'Not installed'),
        'reuse': ('Use your existing installation', 'Compatible', 'Open Admin', 'The standalone installer already set up the service and CLI. Keep both in place.', '1.9.207'),
        'stopped': ('Start the local service', 'Stopped', 'Start service', 'Start the service to search approved folders.', '1.9.207'),
        'upgrade': ('Update the service and CLI', 'Incompatible', 'Review upgrade', 'The extension needs a newer connection protocol. Update both programs together.', '1.9.15'),
        'repair': ('Resume an interrupted install', 'Action needed', 'Resume setup', 'Setup stopped before activation. The previous installation is still available.', '1.9.15'),
    }[state]
    link(295, 144, 'VS Code extension   /   Local setup')
    title(295, 204, heading, caption)
    card(295, 283, 850, 435)
    icon('box', 329, 314, 'teal', 30)
    t(375, 338, 'AIRK for Windows', 22, 'ink', 600)
    badge(892, 311, status, 217, 'teal' if state in ['install', 'reuse'] else 'gold')
    rule(329, 370, 780)
    for x, label in [(330, 'Component'), (686, 'Installed'), (899, 'Bundled')]:
        t(x, 411, label, 16, 'sub', 600)
    for i, label in enumerate(['Local service   ·   airksvc', 'Command line   ·   airk']):
        y = 455+46*i
        t(330, y, label, 18)
        code(686, y, version, 17)
        code(899, y, '1.9.207', 17)
    rule(329, 533, 780)
    t(329, 575, 'Installation folder', 16, 'sub', 600)
    code(329, 610, r'C:\Users\Alex\AppData\Local\AIRK', 18)
    note(328, 642, 782, 'Publisher verified. Folders and agent settings stay unchanged.')
    link(295, 786, 'View setup details', 'file')
    action(744, 756, 132, 'Not now')
    action(894, 756, 251, button, True, 'arrow')


def approve(state):
    app()
    link(274, 133, 'Folders   /   Add folder')
    title(274, 185, 'Approve a folder', 'We’ll keep your search for “settlement date” while the index is built.')
    card(274, 255, 892, 537)
    t(311, 302, 'Source folder', 17, 'ink', 600)
    select(311, 320, 681, 'Choose a folder' if state == 'ambiguous' else r'D:\work\payments', 45)
    action(1005, 320, 125, 'Browse', h=45)
    if state == 'ambiguous':
        note(311, 386, 819, 'Two folders are named payments. Select the exact checkout.', True)
        for i, path in enumerate([r'D:\work\payments', r'D:\archive\payments']):
            box(311, 449+57*i, 819, 48, 'bg', 6, 'line')
            icon('folder', 329, 463+57*i, 'teal')
            code(368, 480+57*i, path, 17)
        t(311, 618, 'Review storage and exclusions after selecting a folder.', 17, 'sub')
        t(1130, 757, 'Waiting for a selection', 16, 'sub', 400, 'end')
    else:
        blocked = state == 'excluded'
        if blocked:
            note(311, 385, 819, 'An exclusion covers this entire folder. Review the rule before indexing.', True)
        else:
            t(311, 413, 'Excluded from indexing', 17, 'ink', 600)
        code(311, 463, 'payments/**' if blocked else '.git/    node_modules/    target/    *.pdf', 17, 'sub')
        link(981, 463, 'Edit exclusions')
        rule(311, 492, 819)
        t(311, 534, 'Private index storage', 17, 'ink', 600)
        code(311, 567, r'C:\Users\Alex\AppData\Local\AIRK\indexes', 17, 'sub')
        t(1130, 566, 'About 18 MB', 16, 'sub', 400, 'end')
        rule(311, 598, 819)
        t(311, 644, 'Watch for saved changes', 17, 'ink', 600)
        toggle(640, 627, False)
        t(311, 677, 'Refresh manually when watching is off.', 16, 'sub')
        t(741, 644, 'Available to AI agents', 17, 'ink', 600)
        badge(1067, 623, 'Off', 63, 'sub')
        t(741, 677, 'Enable for all MCP clients later in Admin.', 16, 'sub')
        action(875, 730, 254, 'Review exclusions' if blocked else 'Approve and index', True, 'arrow')
    rule(274, 708, 892)
    link(312, 757, 'Cancel')


def diagnostics():
    app('Diagnostics')
    title(122, 140, 'Service and diagnostics', 'Local settings for this account')
    card(122, 211, 1196, 265)
    icon('server', 154, 243, 'teal', 27)
    t(198, 265, 'AIRK Service', 22, 'ink', 600)
    badge(358, 242, 'Running', 92)
    t(475, 264, 'Service and CLI   1.9.207', 16, 'sub')
    action(1121, 235, 159, 'Stop service')
    rule(154, 297, 1125)
    for i, (label, desc) in enumerate([('Start at sign-in', 'Otherwise, start AIRK from Admin or the CLI.'), ('Keep running for agents', 'MCP is available on this computer while the service runs.')]):
        t(154, 344+78*i, label, 18, 'ink', 600)
        t(456, 344+78*i, desc, 17, 'sub')
        toggle(1233, 326+78*i, i == 1)
    t(122, 540, 'Index health', 23, 'ink', 600)
    card(122, 565, 1196, 228)
    for i, (name, state, rev, desc, act) in enumerate([
            ('Exporter', 'Ready', '8ab71e2', 'Index current. Sources verified.', 'Refresh now'),
            ('Importer', 'Partial', '35c80bd', 'Text ready. Code links are still building.', 'View progress'),
            ('Specs', 'Failed', '73be801', 'Source moved. Previous index retained.', 'Locate folder')]):
        y = 610+i*76
        if i:
            rule(153, y-45, 1129)
        t(154, y, name, 18, 'ink', 600)
        badge(327, y-21, state, 83, ['teal', 'gold', 'bad'][i])
        code(464, y, rev, 17, 'sub')
        t(628, y, desc, 17, 'sub')
        link(1119, y, act, 'right')
    link(122, 863, 'Read and export 1.9 records', 'book')
    link(1107, 863, 'Copy diagnostics', 'copy')


SKILL_GROUPS = (
    ('Understand and investigate', 'search', (
        ('Navigate', 'Find where a feature starts', True),
        ('Map change', 'Trace callers and consumers', True),
        ('Requirements', 'Check a rule against the code', True),
        ('Troubleshoot', 'Narrow down a failure', False))),
    ('Plan and verify', 'branch', (
        ('Plan', 'Outline the change and checks', True),
        ('Review', 'Look for missed consequences', True),
        ('Test', 'Find gaps in test coverage', False),
        ('Decide', 'Compare design alternatives', False))),
    ('Document and communicate', 'file', (
        ('Issue', 'Draft a reproducible issue', False),
        ('PR', 'Explain a change and its proof', False),
        ('Handoff', 'Prepare the next session', False))),
)


def agents():
    app('Agent setup')
    title(108, 136, 'Connect your agent', 'The default sets where this client starts. All clients can search any folder enabled for MCP.')
    link(1090, 167, 'Shared availability', 'folder')
    card(108, 207, 1224, 251)
    t(140, 246, 'Client', 16, 'sub', 600)
    t(489, 246, 'Default search location', 16, 'sub', 600)
    select(140, 262, 317, 'Codex', 44)
    select(489, 262, 384, 'Payments  ·  3 folders', 44)
    action(907, 262, 190, 'View config', False, 'file', 44)
    action(1110, 262, 190, 'Test connection', True, h=44)
    box(140, 329, 738, 101, 'bg', 7)
    code(161, 357, 'Endpoint        Local HTTP  ·  port 48210', 16)
    code(161, 384, 'Response mode   Terse', 16, 'sub')
    code(161, 410, 'Default         Payments', 16)
    icon('check', 916, 345, 'teal', 23)
    t(948, 364, 'Default search verified', 18, 'teal', 600)
    t(918, 402, '3 folders    ·    6 tools available', 16, 'sub')
    t(108, 527, 'AIRK skills', 25, 'ink', 600)
    badge(248, 505, 'Optional', 100, 'sub')
    link(800, 525, 'Startup and connection test', 'server')
    link(1135, 525, 'Setup examples', 'book')
    card(108, 555, 1224, 306)
    t(142, 608, '11 skills for Codex', 23, 'ink', 600)
    t(142, 646, 'Use one guide at a time or keep a collection for future tasks.', 17, 'sub')
    action(900, 587, 186, 'Choose skills', h=46)
    action(1102, 587, 194, 'Install all 11', True, 'arrow', 46)
    rule(142, 675, 1154)
    t(142, 716, 'Recommended', 16, 'sub', 600)
    for x, glyph, label in [(142, 'search', 'Navigate'), (307, 'branch', 'Map change'),
                            (507, 'table', 'Requirements'), (732, 'file', 'Plan'), (865, 'check', 'Review')]:
        icon(glyph, x, 744, 'teal', 21)
        t(x+31, 761, label, 17, 'ink', 600)
    link(1113, 761, 'View 6 more', 'grid')
    box(109, 793, 1222, 67, 'tint', 9)
    link(142, 834, 'Use a guide once', 'book')
    t(349, 834, 'No installation needed.', 16, 'sub')
    link(875, 834, 'Copy CLI command', 'copy')
    link(1113, 834, 'Manual setup', 'folder')
    t(109, 910, 'Review the destination before installing. Connecting to MCP never adds skills.', 16, 'sub')


def skill_catalog():
    browser('Admin')
    link(110, 165, 'Admin    /    Agent setup')
    title(110, 219, 'Choose AIRK skills', 'Each skill works on its own. Open a guide to see the steps and an example.')
    t(1072, 168, 'Client', 15, 'sub', 600)
    select(1072, 184, 258, 'Codex', 46)
    box(110, 286, 473, 49, 'panel', 8, 'line')
    box(115, 291, 210, 39, 'tint', 6)
    t(220, 317, 'Recommended  ·  5', 16, 'teal', 600, 'middle')
    t(388, 317, 'All 11', 16, 'sub', 600, 'middle')
    box(448, 298, 1, 24, 'line')
    t(514, 317, 'Custom', 16, 'sub', 600, 'middle')
    link(1132, 317, 'Use a guide once', 'book')
    for i, (heading, glyph, items) in enumerate(SKILL_GROUPS):
        x = 110+i*414
        card(x, 364, 392, 407)
        icon(glyph, x+23, 391, 'teal', 22)
        t(x+59, 409, heading, 18, 'ink', 600)
        for j, (label, desc, preferred) in enumerate(items):
            y = 433+81*j
            rule(x+21, y, 350)
            check(x+25, y+21, '', preferred)
            t(x+60, y+36, label, 18, 'ink', 600)
            t(x+60, y+61, desc, 16, 'sub')
            icon('right', x+347, y+28, 'sub', 19)
        if i == 2:
            rule(x+21, 676, 350)
            t(x+25, 715, 'Drafts stay in your client.', 16, 'sub')
            t(x+25, 740, 'AIRK never sends them.', 16, 'sub')
    rule(110, 813, 1220)
    t(110, 858, '5 of 11 selected', 19, 'ink', 600)
    code(110, 894, '~/.agents/skills/', 16, 'sub')
    t(303, 894, 'Shared personal folder', 16, 'sub')
    link(938, 877, 'Cancel')
    action(1056, 845, 274, 'Review 5 skills', True, 'arrow', 49)


def overview():
    app()
    link(112, 126, 'Groups    /    Payments    /    Overview')
    title(112, 190, 'Payments', '3 indexed folders    ·    Index current    ·    Sources verified just now')
    action(1102, 163, 222, 'Open Workbench', True, 'pane', 46)
    card(112, 263, 1212, 146)
    for i, (label, value, detail) in enumerate([
            ('Languages', 'Rust, Python', 'Source and checks'),
            ('Interface', 'CSV export', '3 columns in v1'),
            ('Requirements', 'Payments.xlsx', 'Payouts worksheet'),
            ('Validation', '2 test files', 'Not run')]):
        x = 142+300*i
        if i:
            box(x-28, 290, 1, 92, 'line')
        t(x, 304, label, 16, 'sub', 600)
        t(x, 343, value, 23, 'ink', 600)
        t(x, 377, detail, 16, 'sub')
    card(112, 435, 363, 440)
    t(140, 483, 'Explore', 21, 'ink', 600)
    for i, (glyph, label) in enumerate([('box','Components'), ('branch','Relationships'), ('test','Tests'), ('book','Guidance')]):
        y = 515+i*65
        if i == 1:
            box(125, y, 337, 52, 'tint', 7)
        icon(glyph, 143, y+15, 'teal')
        t(183, y+33, label, 18, 'teal' if i == 1 else 'ink', 600)
        icon('right', 419, y+17)
    link(142, 835, 'Export profile', 'open')
    card(496, 435, 828, 440)
    t(530, 484, 'Who reads the export?', 23, 'ink', 600)
    badge(1179, 461, 'Inferred', 108, 'gold')
    for x, label, path, rev in [(530, 'Exporter', 'src/csv.rs:89', '8ab71e2'), (980, 'Importer', 'tests/payout.rs:31', '35c80bd')]:
        box(x, 523, 306, 140, 'bg', 8, 'line')
        icon('folder', x+20, 546, 'teal', 23)
        t(x+57, 565, label, 19, 'ink', 600)
        code(x+20, 604, path, 17, 'teal')
        dot(x+24, 635)
        t(x+40, 640, 'Current   ·   '+rev, 15, 'sub')
    box(837, 593, 133, 2, 'teal')
    icon('arrow', 951, 582, 'teal', 24)
    t(905, 576, 'CSV v1', 15, 'sub', 600, 'middle')
    t(530, 711, 'Both files put submission date in column two.', 19, 'ink', 600)
    t(530, 747, 'The importer check uses a fixture. It has not read the changed export.', 17, 'sub')
    note(530, 785, 756, 'Compatibility remains open. Compare both sides before changing v1.', True)


def editor(edge=840):
    vscode()
    box(56, 88, edge-56, 844, 'editor')
    t(84, 119, 'exporter    ›    src    ›    csv.rs    ›    write_payout_row', 16, 'sub')
    rule(56, 136, edge-56)
    rows = [
        'pub fn write_payout_row(payout: &Payout) -> Vec<String> {',
        '    let mut row = Vec::new();',
        '    // v1 writes three columns. The settlement date is the submission date.',
        '    // The bank posting date is defined at Payments.xlsx cell Payouts!D18.',
        '    // This function does not read that cell.',
        '    // Column order is id, submission date, amount.',
        '    let settlement_date = payout.submitted_at.date();',
        '    row.push(payout.id.to_string());',
        '    row.push(payout.submitted_at.date().to_string());',
        '    // Lines 88-89 are the id and the submission date.',
        '    // The amount column follows this excerpt.',
        '    // A trim of this span still shows the submission date.',
        '    let _ = settlement_date;',
        '    row.push(payout.amount.clone());',
        '    debug_assert_eq!(row.len(), 3);',
        '    row', '}']
    y = 183
    for n, row in enumerate(rows, 81):
        if n == 87:
            box(57, y-25, edge-57, 36, 'tint')
            box(199, y-23, 161, 31, '99e0d1' if palette == LIGHT else '285e61', 3)
            box(60, y-25, 3, 36, 'teal')
        t(107, y, n, 16, 'teal' if n == 87 else 'faint', 400, 'end', True)
        color = 'sub' if '//' in row else 'ink'
        if len(row) > 66:
            a, b = row[:row.rindex(' ', 0, 65)], row[row.rindex(' ', 0, 65):]
            code(122, y, a, 17, color)
            y += 30
            code(122, y, '       '+b, 17, color)
        elif n == 81:
            code(122, y, 'pub fn', 17, 'violet')
            code(188, y, 'write_payout_row', 17, 'blue')
            code(338, y, row[23:], 17)
        elif row.startswith('    let'):
            code(160, y, 'let', 17, 'violet')
            code(199, y, row[8:], 17)
        else:
            code(122, y, row, 17, color)
        y += 36


RESULTS = [
    ('code', 'Edit site', 'csv.rs:87–89', 'Column two uses payout.submitted_at.date().', 'Exporter', 'teal'),
    ('table', 'Requirement', 'Payments.xlsx', 'Payouts!D18 defines the bank posting date.', 'Specs', 'blue'),
    ('test', 'Test', 'test_csv_export.py:27', 'Checks the source spelling. Test not run.', 'Exporter', 'violet'),
    ('branch', 'Possible consumer', 'payout.rs:31', 'The importer fixture expects submission date.', 'Importer', 'gold')
]


BASIS = ['Observed assignment', 'Documented definition', 'Source check', 'Inferred from fixture']


def modes(x, y, active, compact=False):
    widths = (114, 80, 136) if compact else (132, 94, 157)
    h = 39 if compact else 52
    box(x, y, sum(widths)+8, h, 'dim', 8)
    left = x + 4
    for label, w in zip(['Overview', 'Find', 'Map change'], widths):
        selected = label == active
        if selected:
            box(left, y+4, w, h-8, 'panel', 6, 'line')
        t(left+w/2, y+h/2+6, label, 16 if compact else 17, 'teal' if selected else 'sub', 600, 'middle')
        left += w


def result(i, y, selected=True):
    glyph, role, path, reason, root, color = RESULTS[i]
    box(864, y, 552, 101, 'panel', 9, 'line')
    icon(glyph, 881, y+15, color, 21)
    t(914, y+32, role, 17, color, 600)
    code(1373-len(path)*8.8, y+32, path, 16)
    icon('open', 1382, y+17, 'sub', 17)
    t(883, y+62, reason, 17)
    t(883, y+86, root+'    ·    '+BASIS[i], 14, 'sub', 600)
    if selected:
        icon('check', 1379, y+68, 'teal', 19)


def workbench(state='workbench'):
    editor()
    box(840, 44, 600, 888, 'bg')
    box(840, 44, 1, 888, 'line')
    t(865, 78, 'AIRK WORKBENCH', 15, 'sub', 600)
    icon('sun', 1299, 59)
    icon('more', 1341, 59)
    icon('x', 1391, 59)
    where(864, 100, 552, 'Payments   ·   3 folders')
    filtered = state in ('filter', 'sort', 'empty-results', 'categories')
    overview_mode = state == 'workbench-overview'
    modes(864, 155, 'Overview' if overview_mode else 'Find' if filtered else 'Map change', True)
    if state == 'refreshing':
        link(1310, 180, 'Cancel', 'x')
    else:
        link(1310, 180, 'Refresh', 'refresh')
    if overview_mode:
        panel_overview()
        return
    box(864, 210, 552, 48, 'panel', 7, 'teal', 1.5)
    icon('search', 880, 224, 'teal')
    code(916, 240, 'settlement date' if filtered else 'settlement_date', 19)
    icon('x', 1323, 225)
    box(1360, 211, 55, 46, 'primary', 6)
    icon('arrow', 1376, 222, 'on', 24)
    t(864, 300, 'Sort by', 16, 'sub')
    select(929, 274, 203, 'By category' if state in ('categories', 'filter', 'sort') else 'Best match')
    link(1162, 299, 'CLI', 'copy')
    action(1280, 274, 136, 'Filter  (1)' if filtered else 'Filter', glyph='filter', h=38)
    if state in ('loading', 'empty-results'):
        empty = state == 'empty-results'
        if empty:
            badge(864, 335, 'Only .pptx   ×', 123, 'sub')
        icon('search' if empty else 'clock', 1118, 459, 'teal', 44)
        t(1140, 558, 'No matches with these filters' if empty else 'Searching 3 folders…', 23, 'ink', 600, 'middle')
        t(1140, 595, 'Try all file types.' if empty else 'Checking saved files and related tests.', 17, 'sub', 400, 'middle')
        action(1050, 633, 180, 'Clear filters' if empty else 'Cancel search', empty)
        return
    if filtered:
        badge(864, 331, 'Exclude .md   ×', 142, 'sub')
        link(1313, 352, 'Clear filters')
        note(864, 375, 552, 'Filters may hide contracts or tests.', True)
        for y, i, label in [(466, 0, 'Code'), (614, 2, 'Tests'), (762, 1, 'Documents')]:
            t(864, y-10, label, 15, 'sub', 600)
            result(i, y, False)
        if state == 'sort':
            box(932, 320, 265, 248, 'dim', 10)
            box(929, 315, 265, 248, 'panel', 9, 'line')
            for i, label in enumerate(['Best match', 'Code first', 'Documents first', 'By category', 'File path']):
                y = 352+i*45
                if i == 3:
                    box(938, y-27, 247, 40, 'tint', 6)
                    icon('check', 950, y-17, 'teal')
                t(983, y, label, 17, 'teal' if i == 3 else 'ink')
        elif state == 'filter':
            box(994, 323, 424, 576, 'dim', 10)
            box(987, 317, 429, 577, 'panel', 10, 'line')
            t(1011, 357, 'Filter results', 21, 'ink', 600)
            link(1303, 355, 'Clear filters')
            action(1011, 378, 154, 'Code only', h=36)
            action(1177, 378, 214, 'Hide documents', h=36)
            t(1011, 455, 'Categories', 16, 'sub', 600)
            for i, label in enumerate(['Code', 'Tests', 'Documents', 'Configuration', 'Miscellaneous']):
                check(1011+(i%2)*190, 475+36*(i//2), label)
            t(1011, 606, 'Language', 16, 'sub', 600)
            select(1011, 621, 379, 'All languages')
            t(1011, 697, 'File types', 16, 'sub', 600)
            select(1011, 712, 139, 'Exclude')
            box(1161, 712, 229, 38, 'bg', 6, 'line')
            code(1177, 737, '.md', 17)
            t(1011, 785, 'Applies to this search only.', 16, 'sub')
            link(1011, 852, 'Cancel')
            action(1210, 825, 180, 'Apply filters', True)
        else:
            link(865, 904, 'More results', 'plus')
        return
    partial = state == 'partial'
    if partial:
        note(864, 331, 552, 'Text ready. Importer code links are still building.', True)
    else:
        waiting = state == 'refreshing'
        unknown = state == 'unknown'
        status = ('Refreshing  ·  Showing earlier results' if waiting else
                  'Freshness unknown  ·  Indexed 2 hours ago' if unknown else
                  'Index current  ·  4 sources verified')
        dot(870, 348, 'gold' if waiting or unknown else 'teal')
        t(884, 354, status, 16, 'gold' if waiting or unknown else 'sub')
        if waiting:
            link(1271, 354, 'View progress')
            box(864, 362, 552, 3, 'dim', 1)
            box(864, 362, 215, 3, 'teal', 1)
    for i in range(3 if partial else 4):
        result(i, 389+i*110 if partial else 375+i*110)
    if state == 'expired':
        note(864, 822, 552, 'The index changed. Refresh to see current results.', True)
        link(864, 908, 'Refresh results', 'refresh')
    else:
        link(865, 844, 'More results', 'plus')
        t(1215, 844, 'Per page', 16, 'sub')
        select(1312, 819, 104, '4', 34)
        action(864, 869, 276, 'Preview 3 citations' if partial else 'Preview 4 citations', True, 'copy', 43)
        t(1412, 896, 'Nothing sent', 15, 'sub', 400, 'end')


def inspect(kind):
    slide = kind == 'slide'
    sheet = kind == 'evidence'
    editor()
    box(56, 44, 1384, 888, 'bg')
    path, locator, ref = {
        'evidence': ('Payments.xlsx', 'Payouts  /  D18', '73be801'),
        'document': ('export.docx', 'Export rules  /  Paragraph 2', 'd9ee210'),
        'slide': ('Payout review.pptx', 'Slide 4  /  Field definitions', '4ea2a91')
    }[kind]
    link(100, 102, 'Workbench    /    Map change    /    Evidence')
    title(100, 169, path, locator)
    action(959, 139, 183, 'Open original', glyph='open')
    action(1156, 139, 236, 'Copy location', True, 'copy')
    card(100, 246, 817, 592)
    card(939, 246, 453, 592)
    icon('table' if sheet else 'file', 132, 278, 'teal', 24)
    t(169, 298, 'Indexed preview', 21, 'ink', 600)
    badge(730, 276, 'Read only', 145, 'sub')
    rule(100, 329, 817)
    if sheet:
        code(136, 382, 'D18', 18, 'teal')
        t(213, 382, 'Settlement date: the date the bank posts the payout.', 17)
        box(133, 419, 748, 240, 'bg', 6, 'line')
        box(134, 465, 746, 193, 'panel')
        box(134, 465, 65, 193, 'bg')
        for i, n in enumerate([17, 18, 19]):
            t(165, 507+i*64, n, 16, 'teal' if i == 1 else 'sub', 600, 'middle')
            rule(134, 465+i*64, 746)
        for x in [199, 340]:
            box(x, 419, 1, 240, 'line')
        t(266, 449, 'C', 17, 'sub', 600)
        t(609, 449, 'D', 17, 'teal', 600)
        t(217, 570, 'Field', 17)
        box(341, 529, 540, 64, 'tint', 0, 'teal', 2)
        box(876, 588, 10, 10, 'teal')
        t(359, 569, 'Settlement date: the date the bank posts the payout.', 17)
        rule(133, 715, 748)
        t(162, 753, 'Payouts', 17, 'teal', 600)
        box(143, 764, 102, 3, 'teal')
    else:
        box(136, 374, 744, 389, 'bg', 5, 'line')
        box(173, 424, 60, 5, 'teal')
        t(173, 496, 'Field definitions' if slide else 'Export rules', 32, 'ink', 700)
        box(173, 541, 661, 55, 'tint', 5)
        t(188, 576, 'Settlement date is the bank posting date.' if slide else 'Archive copies preserve approved text.', 21)
        t(173, 710, '04    /    Slide text only' if slide else 'Paragraph 2    ·    Original heading retained', 16, 'sub')
    t(970, 298, 'Source details', 21, 'ink', 600)
    rule(939, 329, 453)
    badge(970, 358, 'Documented', 126)
    badge(1110, 358, 'Current' if sheet else ('Unavailable' if slide else 'Stale'), 114, 'teal' if sheet else 'gold')
    t(970, 435, 'Indexed revision', 16, 'sub', 600)
    code(970, 468, ref, 18)
    if sheet:
        t(970, 524, 'Referenced by', 16, 'sub', 600)
        link(970, 564, 'Exporter  /  src/csv.rs:84', 'code')
        t(970, 607, 'The writer names this cell in a comment.', 16)
        t(970, 634, 'It reads the submission date from code.', 16)
        note(969, 691, 391, 'Importer compatibility is open.', True)
        link(970, 792, 'Inspect test   ·   Not run', 'test')
    else:
        t(970, 543, 'Original unavailable' if slide else 'Saved file changed', 19, 'gold', 600)
        t(970, 585, 'This previous preview is for reference only.', 16)
        t(970, 616, 'Recheck the source before citing it.', 16)
        action(970, 678, 197, 'Locate original' if slide else 'Refresh index', True)
        box(950, 130, 450, 80, 'bg')
        action(1160, 138, 232, 'Back to results', glyph='arrow')


def citations(copied):
    workbench()
    emit('<rect width="1440" height="960" fill="#04121c" opacity=".64"/>')
    card(227, 91, 986, 778)
    t(266, 153, 'Preview citations', 28, 'ink', 600)
    icon('x', 1150, 129, size=27)
    t(266, 199, '4 selected    ·    Payments    ·    No filters    ·    More results available', 17, 'sub')
    t(266, 254, 'Markdown', 17, 'sub', 600)
    box(266, 270, 908, 423, 'bg', 8, 'line')
    lines = [
        '## Settlement date', 'Payments · 3 folders · 4 selected · no filters · more results available', '',
        '- [Writer](exporter/src/csv.rs#L89) · 8ab71e2', '  Observed in the writer. Column two uses the submission date.',
        '- [Definition](payments/Payments.xlsx) · Payouts!D18 · 73be801', '  Documented in the workbook. Settlement date means the bank posting date.',
        '- [Source check](exporter/checks/test_csv_export.py#L27) · 8ab71e2', '  Checks the spelling. Test not run.',
        '- [Possible consumer](importer/tests/payout.rs#L31) · 35c80bd', '  Inferred from fixture. It expects submission date.', '',
        '**Open question** Will the importer accept a changed v1 export?']
    for i, line in enumerate(lines):
        code(289, 305+i*30, line, 17, 'teal' if line.startswith(('-', '#')) else 'ink')
    t(266, 737, 'Only the text above will be copied. AIRK sends nothing.', 17, 'sub')
    rule(228, 767, 984)
    if copied:
        icon('check', 266, 807, 'teal', 24)
        t(301, 827, 'Copied 4 citations to the clipboard', 18, 'teal', 600)
        action(1033, 796, 141, 'Done', True, h=46)
    else:
        link(266, 823, 'Back to results')
        action(946, 795, 228, 'Copy Markdown', True, 'copy', 46)


def console(scoped=False, brief=False, access=False, skills=False):
    box(0, 0, 1440, 960, '101923')
    box(0, 0, 1440, 61, '223041')
    box(17, 11, 306, 50, '101923', 8)
    code(42, 44, '>_', 24, 'teal')
    t(92, 43, 'PowerShell', 19, 'ink', 600)
    icon('x', 279, 26)
    icon('plus', 344, 24)
    icon('down', 387, 24)
    t(1400, 42, '─       □       ×', 19, 'sub', 400, 'end')
    if skills:
        skills_console()
        return
    if access:
        access_console()
        return
    if brief:
        brief_console()
        return
    if scoped:
        for y, cmd in [(126, 'rk group show Payouts'),
                       (505, 'rk search PAY-1047 --in group:Payouts --exclude-ext .md --sort code-first'),
                       (904, '')]:
            code(60, y, r'PS D:\work>', 22, 'sub')
            code(225, y, cmd, 22, 'teal')
        code(60, 193, 'Payouts    /    Work    /    1 repository + 1 folder    /    1 exclusion', 21)
        rule(60, 221, 1310)
        for i, (_, path, mode, color) in enumerate(PAYOUTS):
            code(60, 277+54*i, mode, 21, color)
            code(349, 277+54*i, path, 21)
        code(60, 571, 'Payouts    /    Code first    /    Excluding .md    /    Saved files checked', 21, 'sub')
        rule(60, 600, 1310)
        for i, (_, name, path, loc, reason, color) in enumerate(GROUP_HITS):
            y = 659+i*106
            code(60, y, str(i+1)+'  '+name, 21, color)
            code(297, y, path+'   '+loc, 21)
            code(297, y+36, reason, 20, 'sub')
        code(60, 854, '2 matches    /    Work revision 52cad09', 20, 'sub')
        box(225, 883, 12, 26, 'teal')
        return
    code(61, 135, r'PS D:\work\payments>', 23, 'sub')
    code(335, 135, 'airk map settlement_date --in group:Payments', 23, 'teal')
    code(61, 210, 'Payments   /   Index current   /   4 sources verified', 22, 'sub')
    rule(61, 244, 1310)
    for i, (name, path, desc, rev) in enumerate([
        ('Observed', 'exporter/src/csv.rs:87–89', 'Column two uses payout.submitted_at.date().', '8ab71e2'),
        ('Documented', 'payments/Payments.xlsx  ·  Payouts!D18', 'Settlement date means the bank posting date.', '73be801'),
        ('Source check', 'exporter/checks/test_csv_export.py:27', 'Checks the source spelling. Test not run.', '8ab71e2'),
        ('Inferred consumer', 'importer/tests/payout.rs:31', 'The importer fixture expects submission date.', '35c80bd')]):
        y = 306+111*i
        code(61, y, f'{i+1}  {name}', 22, RESULTS[i][-1])
        code(391, y, path, 22)
        code(1263, y, rev, 21, 'sub')
        code(391, y+38, desc, 21, 'sub')
    rule(61, 737, 1310)
    code(61, 797, 'Open question   Will the importer accept a changed v1 export?', 22, 'gold')
    code(61, 848, 'More results    airk map settlement_date --in group:Payments --continue p_7Bk2', 21, 'teal')
    code(61, 918, r'PS D:\work\payments>', 23, 'sub')
    box(336, 896, 12, 26, 'teal')



def help_view():
    app('Agent setup')
    link(118, 126, 'Agent setup    /    Setup examples')
    title(118, 190, 'Use AIRK with your agent', 'Use one agent. Try the guide first or add skills to your personal folder.')
    card(118, 260, 322, 566)
    t(147, 308, 'Clients', 21, 'ink', 600)
    for i, name in enumerate(['Codex', 'Claude Code', 'Copilot in VS Code', 'Copilot CLI', 'Grok CLI', 'Antigravity CLI']):
        y = 340+i*67
        if not i:
            box(131, y, 295, 51, 'tint', 7)
        t(152, y+33, name, 18, 'teal' if not i else 'ink', 600 if not i else 400)
        icon('right', 388, y+15, 'sub')
    card(466, 260, 856, 566)
    t(503, 309, 'Codex', 23, 'ink', 600)
    badge(1138, 285, 'Local client', 142)
    rule(502, 335, 785)
    for i, (heading, detail, example) in enumerate([
            ('Connect the server', 'Start in Payments. All clients can search the folders you enable for MCP.', 'Review shared availability and client defaults'),
            ('Use a guide once', 'Try the workflow in this session. No files will be installed.', 'Ask AIRK for its Review guide and check my change for missed callers.'),
            ('Keep the collection', 'Choose Install all 11 in Agent setup, or ask a client with local write access.', 'Preview all AIRK skills for Codex. After my review, install missing ones.')]):
        y = 379+i*150
        dot(520, y-7, 'tint', 17)
        t(520, y-1, i+1, 16, 'teal', 600, 'middle')
        t(556, y, heading, 19, 'ink', 600)
        t(556, y+35, detail, 16, 'sub')
        if i:
            box(556, y+54, 725, 45, 'bg', 6)
            t(572, y+82, example, 16)
            icon('copy', 1243, y+66, 'teal')
        else:
            link(556, y+79, example, 'open')
    link(467, 880, 'Manual installation', 'folder')
    link(1124, 880, 'Remove a skill', 'book')


def location_tree(x, y, w, step):
    """Shared Work example. A partial parent has a dash, an exclusion a minus in a circle."""
    rows = [
        (0, 'apps', 'folder', 'partial'),
        (1, 'payments-api', 'branch', 'repo'),
        (2, 'fixtures/demo', 'branch', 'nested'),
        (1, 'payments-ui', 'branch', ''),
        (1, 'payments-api-old', 'branch', ''),
        (0, 'specs', 'folder', 'partial'),
        (1, 'Payments', 'folder', 'folder'),
        (2, 'Drafts', 'folder', 'exclude'),
        (0, 'archive', 'folder', ''),
    ]
    box(x, y, w, 40, 'bg', 7, 'line')
    icon('search', x+13, y+11, 'sub', 18)
    t(x+44, y+26, 'Filter locations by name or path', 16, 'sub')
    for label, dx in [('All folders', 3), ('Repositories', 132)]:
        t(x+dx, y+74, label, 16, 'teal' if dx == 3 else 'sub', 600)
    rule(x, y+86, w)
    box(x+2, y+84, 81, 3, 'teal')
    link(x+w-135, y+74, 'Entire selection')
    for i, (depth, label, glyph, state) in enumerate(rows):
        cy = y+98+step*i+step/2
        left = x+32+depth*27
        if state in ('repo', 'folder', 'exclude'):
            box(x, cy-step/2+1, w, step-2, 'warm' if state == 'exclude' else 'tint', 6)
        if state in ('partial', 'repo', 'folder'):
            icon('down', left-24, cy-8, size=16)
        if state == 'exclude':
            dot(left+9, cy, 'gold', 9)
            box(left+4, cy-1, 10, 2, 'warm')
        elif state == 'partial':
            box(left, cy-9, 18, 18, 'panel', 4, 'teal')
            box(left+4, cy-1, 10, 2, 'teal')
        else:
            check(left, cy-9, '', state in ('repo', 'folder'))
        icon(glyph, left+32, cy-10, 'teal' if glyph == 'branch' else 'sub')
        t(left+64, cy+6, label, 17, 'ink', 600 if state in ('repo', 'folder') else 400)
        if state in ('repo', 'folder'):
            t(x+w-38, cy+5, 'This repository' if state == 'repo' else 'Include subtree', 15, 'teal', 600, 'end')
            icon('down', x+w-30, cy-8, 'teal', 17)
        elif state in ('nested', 'exclude'):
            excluded = state == 'exclude'
            t(x+w-38, cy+5, 'Excluded' if excluded else 'Nested repository', 15,
              'gold' if excluded else 'sub', 600 if excluded else 400, 'end')
            icon('x' if excluded else 'more', x+w-30, cy-8, 'sub', 17)
        else:
            icon('more', x+w-30, cy-9, 'sub', 18)


def locations():
    editor()
    box(840, 44, 600, 888, 'bg')
    box(840, 44, 1, 888, 'line')
    t(865, 78, 'AIRK WORKBENCH', 15, 'sub', 600)
    icon('sun', 1299, 59)
    icon('more', 1341, 59)
    icon('x', 1391, 59)
    t(864, 133, 'Where to search', 25, 'ink', 700)
    select(1158, 104, 258, 'Work   ·   Indexed folder', 40)
    link(864, 188, 'This repository', 'branch')
    link(1052, 188, 'This folder', 'folder')
    link(1268, 188, 'Saved groups', 'grid')
    card(864, 216, 552, 503)
    location_tree(880, 232, 520, 42)
    t(865, 761, '1 repository   +   1 folder   ·   1 exclusion', 17, 'ink', 600)
    t(865, 793, 'Nested repositories stay out unless selected.', 16, 'sub')
    rule(864, 831, 552)
    link(865, 884, 'Save as group', 'grid')
    action(1139, 855, 107, 'Cancel', h=44)
    action(1260, 855, 156, 'Apply', True, h=44)


PAYOUTS = [
    ('branch', 'apps/payments-api', 'This repository', 'teal'),
    ('folder', 'specs/Payments', 'Include subtree', 'teal'),
    ('folder', 'specs/Payments/Drafts', 'Exclude subtree', 'gold'),
]


def browser_locations():
    browser('Workbench')
    link(60, 161, 'Workbench')
    t(164, 161, '/    Find    /    PAY-1047', 16, 'sub')
    t(60, 219, 'Where to search', 32, 'ink', 700)
    select(357, 184, 312, 'Work   ·   Indexed folder', 44)
    link(1233, 212, 'Saved groups', 'grid')
    card(60, 253, 755, 595)
    location_tree(84, 277, 707, 49)
    card(840, 253, 540, 595)
    t(871, 303, 'Selected locations', 23, 'ink', 600)
    t(871, 338, '1 repository   +   1 folder   ·   1 exclusion', 16, 'sub')
    for i, (glyph, path, mode, color) in enumerate(PAYOUTS):
        y = 369+i*74
        icon(glyph, 872, y+8, color, 22)
        code(911, y+22, path, 18)
        t(911, y+47, mode, 15, color, 600)
        icon('x', 1328, y+14, 'sub', 18)
    rule(871, 598, 478)
    check(872, 625, 'Save as group')
    t(872, 687, 'Group name', 16, 'sub', 600)
    box(872, 702, 477, 46, 'panel', 7, 'teal', 1.6)
    t(888, 731, 'Payouts', 18)
    box(957, 714, 1, 22, 'teal')
    t(872, 783, 'Only locations and exclusions are saved.', 16, 'sub')
    t(872, 810, 'You can edit this group in Admin.', 16, 'sub')
    icon('branch', 62, 890, 'teal')
    t(94, 906, 'This repository skips nested checkouts. Choose Entire subtree to include them.', 16, 'sub')
    action(1040, 875, 119, 'Cancel', h=46)
    action(1175, 875, 205, 'Save and apply', True, h=46)


def groups(in_editor):
    if in_editor:
        app('Groups', editor=True)
        box(-262, -44, 262, 888, 'side')
        box(-1, -44, 1, 888, 'line')
        t(-241, -15, 'AIRK', 15, 'sub', 600)
        icon('more', -44, -33)
        for y, heading in [(30, 'INDEXED FOLDERS'), (150, 'SAVED GROUPS')]:
            icon('down', -249, y-13, size=16)
            t(-226, y, heading, 14, 'sub', 600)
        icon('folder', -238, 57, 'teal')
        t(-204, 73, 'Work', 16)
        dot(-30, 67)
        box(-262, 169, 261, 43, 'tint')
        icon('grid', -238, 180, 'teal')
        t(-204, 197, 'Payouts', 16, 'teal', 600)
        link(-238, 255, 'New group', 'plus')
        rule(-242, 286, 220)
        link(-238, 329, 'Open Admin', 'grid')
        link(-238, 375, 'Open Workbench', 'pane')
        dot(-235, 812)
        t(-220, 818, 'Service running', 15, 'sub')
        emit('<g transform="translate(44 107)">')
    else:
        browser('Admin')
        t(110, 181, 'Admin', 32, 'ink', 700)
        for label, x in [('Folders', 110), ('Groups', 236), ('Diagnostics', 362), ('Agent setup', 539)]:
            t(x, 238, label, 18, 'teal' if x == 236 else 'sub', 600)
        rule(110, 258, 1220)
        box(236, 255, 62, 4, 'teal', 2)
        emit('<g transform="translate(110 290)">')
    w = 1034 if in_editor else 1220
    title(0, 32, 'Saved groups', 'Use a group for a search or a client default. Group edits never enable folders for MCP.')
    action(w-173, 0, 173, 'New group', glyph='plus', h=44)
    card(0, 98, w, 528)
    box(30, 126, 49, 49, 'tint', 10)
    icon('grid', 42, 138, 'teal', 25)
    t(97, 148, 'Payouts', 24, 'ink', 700)
    t(97, 175, '1 repository   +   1 folder   ·   1 exclusion', 16, 'sub')
    action(w-292, 129, 207, 'Open Workbench', True, 'pane', 44)
    icon('more', w-58, 140, size=22)
    rule(1, 204, w-2)
    for x, text in [(32, 'Indexed folder'), (237, 'Relative path'), (w-333, 'Selection')]:
        t(x, 246, text, 15, 'sub', 600)
    for i, (glyph, path, mode, color) in enumerate(PAYOUTS):
        y = 266+72*i
        rule(32, y, w-64)
        icon('folder', 32, y+25, 'sub')
        t(66, y+42, 'Work', 17)
        icon(glyph, 237, y+25, color)
        code(271, y+42, path, 17)
        badge(w-333, y+22, mode, 155, color)
        icon('more', w-62, y+24)
    rule(1, 482, w-2)
    link(32, 527, 'Edit locations', 'folder')
    link(223, 527, 'Copy CLI command', 'copy')
    link(w-251, 527, 'Set workspace default', 'grid')
    box(1, 554, w-2, 71, 'side', 10)
    icon('branch', 32, 578, 'teal', 22)
    t(70, 595, 'Nested repositories are outside this group. Editing the group leaves the Work index unchanged.', 16, 'sub')
    emit('</g></g>' if in_editor else '</g>')


def appearance(in_editor):
    if in_editor:
        workbench()
        x, y = 1098, 92
        box(1292, 52, 34, 34, 'tint', 7)
        icon('sun', 1299, 59, 'teal')
    else:
        browser_workbench('browser-workbench')
        x, y = 1082, 111
    for d in [12, 8, 4]:
        emit(f'<rect x="{x-d}" y="{y-d/2}" width="{318+2*d}" height="{287+1.5*d}" rx="14" fill="#071522" opacity="0.06"/>')
    card(x, y, 318, 287)
    t(x+21, y+38, 'Appearance', 19, 'ink', 600)
    choices = ['Follow editor' if in_editor else 'Follow system', 'Light', 'Dark']
    for i, label in enumerate(choices):
        top = y+57+i*49
        if not i:
            box(x+10, top, 298, 46, 'tint', 6)
        box(x+24, top+12, 33, 22, 'ffffff' if i != 2 else '202b36', 4, 'faint')
        if not i:
            box(x+40, top+12, 17, 22, '202b36', 2)
        box(x+29, top+18, 22, 2, '7e9b9f')
        box(x+29, top+24, 13, 3, '21a589')
        t(x+75, top+29, label, 17, 'teal' if not i else 'ink', 600 if not i else 400)
        if not i:
            icon('check', x+273, top+13, 'teal')
    rule(x+20, y+213, 278)
    t(x+22, y+243, 'Applies to AIRK in VS Code.' if in_editor else 'Applies to AIRK in this browser.', 15, 'sub')
    t(x+22, y+266, 'High contrast takes priority.', 15, 'sub')


def where(x, y, w, label, h=40):
    box(x, y, w, h, 'panel', 7, 'line')
    t(x+14, y+h/2+6, 'Where', 16, 'sub', 600)
    box(x+78, y+10, 1, h-20, 'line')
    icon('grid', x+94, y+h/2-9, 'teal', 18)
    t(x+123, y+h/2+6, label, 16, 'ink', 600)
    icon('down', x+w-29, y+h/2-9, 'sub', 18)


def narrow():
    editor(1028)
    box(1028, 44, 412, 888, 'bg')
    box(1028, 44, 1, 888, 'line')
    t(1050, 78, 'AIRK WORKBENCH', 15, 'sub', 600)
    icon('sun', 1299, 59)
    icon('more', 1343, 59)
    icon('x', 1390, 59)
    where(1050, 100, 368, 'Payments  ·  3 folders')
    modes(1050, 155, 'Map change', True)
    icon('refresh', 1399, 165, 'teal', 19)
    box(1050, 213, 368, 46, 'panel', 7, 'teal', 1.5)
    icon('search', 1065, 226, 'teal')
    code(1100, 242, 'settlement_date', 18)
    icon('x', 1331, 226)
    box(1369, 214, 48, 44, 'primary', 6)
    icon('arrow', 1382, 225, 'on', 22)
    select(1050, 275, 221, 'Best match')
    action(1285, 275, 133, 'Filter', glyph='filter', h=38)
    dot(1056, 346)
    t(1070, 351, 'Index current  ·  4 verified', 15, 'sub')
    t(1418, 351, '4 selected', 15, 'teal', 600, 'end')
    card(1050, 371, 368, 448)
    summaries = ['Column two uses the submission date.', 'Settlement means bank posting date.',
                 'Checks source spelling. Test not run.', 'The fixture expects submission date.']
    for i, (glyph, role, path, _, root, color) in enumerate(RESULTS):
        y = 371 + 112*i
        if i:
            rule(1067, y, 334)
        else:
            box(1051, y+1, 366, 110, 'tint', 9)
            box(1050, y+12, 3, 88, 'teal', 2)
        icon(glyph, 1067, y+16, color, 20)
        t(1099, y+32, ['Observed write', 'Documented rule', 'Source check', 'Inferred consumer'][i], 17, color, 600)
        check(1381, y+16, '')
        code(1068, y+62, 'Payments.xlsx  ·  Payouts!D18' if i == 1 else root+' / '+path, 15)
        t(1068, y+90, summaries[i], 16, 'sub')
    link(1050, 854, 'More results', 'plus')
    t(1251, 854, 'Per page', 15, 'sub')
    select(1328, 830, 90, '4', 33)
    action(1050, 877, 368, 'Preview 4 citations', True, 'copy', 40)



def browser(active):
    """Shared toolbar and site navigation for the standalone browser."""
    box(0, 0, 1440, 960, 'bg')
    box(0, 0, 1440, 48, 'shell')
    emit(f'<path d="M34 16l-9 8 9 8M25 24h19" fill="none" stroke="{c("sub")}" stroke-width="2"/>')
    icon('arrow', 64, 14, 'faint')
    icon('refresh', 107, 14)
    box(153, 6, 1196, 36, 'panel', 18, 'line')
    dot(177, 24, 'teal', 5)
    t(194, 30, '127.0.0.1:48210  /  '+active.lower(), 16, 'sub')
    icon('more', 1383, 12, 'sub', 24)
    box(0, 48, 1440, 68, '112e3b')
    mark(46, 67, '78e1c4')
    t(84, 91, 'AIRK', 24, 'ffffff', 700)
    for label, x, w in [('Workbench', 217, 97), ('Admin', 364, 55), ('Help', 470, 39)]:
        on = label == active
        t(x, 89, label, 18, '91ebd4' if on else 'e2ecf0', 600)
        if on:
            box(x-4, 112, w+8, 4, '81e7cf', 2)
    dot(1036, 82, '81e7cf')
    t(1050, 88, 'Local service running', 15, 'd7e2e8')
    box(1217, 69, 1, 26, '3d5965')
    icon('sun', 1244, 72, 'd7e2e8')
    t(1275, 88, 'Follow system', 15, 'ffffff')
    icon('down', 1385, 73, 'd7e2e8', 18)


GROUP_HITS = [
    ('code', 'Code', 'apps/payments-api/src/payouts.rs', 'Line 87',
     'PAY-1047  ·  Use the bank posting date.', 'teal'),
    ('table', 'Requirement', 'specs/Payments/Requirements.xlsx', 'Definitions!B27',
     'PAY-1047  ·  Report the settlement date in UTC.', 'blue'),
]


def payout_results():
    badge(50, 355, 'Exclude .md   ×', 142, 'sub')
    link(489, 376, 'Clear filters')
    for i, (glyph, name, path, loc, reason, color) in enumerate(GROUP_HITS):
        y = 408+i*159
        box(50, y, 545, 143, 'panel' if i else 'tint', 9, 'line' if i else 'teal')
        icon(glyph, 70, y+21, color, 22)
        t(107, y+38, name, 18, color, 600)
        t(573, y+38, loc, 16, 'ink', 400, 'end', True)
        code(70, y+74, path, 17)
        t(70, y+113, reason, 17, 'sub')
        icon('check', 548, y+97, 'teal')
    t(50, 757, '2 matches   ·   1 repository and 1 folder searched', 16, 'sub')
    rule(50, 789, 545)
    icon('folder', 51, 816, 'gold')
    t(83, 832, 'Excluded   specs/Payments/Drafts', 16, 'gold')
    link(50, 882, 'Edit group', 'grid')
    card(621, 355, 769, 538)
    icon('code', 649, 382, 'teal', 25)
    t(690, 402, 'payouts.rs', 23, 'ink', 600)
    badge(1243, 378, 'Read only', 116, 'sub')
    t(650, 438, 'Work   /   apps   /   payments-api   /   src     ·     Revision 52cad09', 16, 'sub')
    rule(622, 460, 767)
    box(646, 490, 719, 219, 'editor', 7, 'line')
    for i, line in enumerate(['let mut row = Vec::new();', 'row.push(id.to_string());',
                              '// PAY-1047  ·  Use the bank posting date.',
                              'row.push(payout.posted_at.date().to_string());', 'row.push(amount);']):
        y = 535+35*i
        if i == 2:
            box(647, y-24, 717, 35, 'tint')
            box(647, y-24, 3, 35, 'teal')
        code(668, y, str(85+i), 16, 'sub')
        code(719, y, line, 17, 'teal' if i == 2 else 'ink')
    link(650, 763, 'Compare with Definitions!B27', 'table')
    rule(622, 798, 767)
    link(649, 852, 'Copy location', 'copy')
    action(1158, 824, 202, 'Open original', glyph='open', h=43)


def browser_workbench(name):
    browser('Workbench')
    scoped = name == 'browser-payouts'
    find = name == 'browser-find' or scoped
    sheet = name == 'browser-sheet' or find
    t(50, 178, 'Workbench', 32, 'ink', 700)
    where(282, 146, 398, 'Payouts   ·   Saved group' if scoped else 'Payments   ·   3 folders', 42)
    link(992, 174, 'Copy CLI command', 'copy')
    link(1212 if scoped else 1240, 174, 'Review refresh' if scoped else 'Refresh', 'refresh')
    overview_mode = name == 'browser-overview'
    modes(50, 216, 'Overview' if overview_mode else 'Find' if find else 'Map change')
    if overview_mode:
        browser_overview()
        return
    box(458, 216, 748, 52, 'panel', 8, 'line')
    icon('search', 478, 231, 'sub', 22)
    code(518, 249, 'PAY-1047' if scoped else 'settlement date' if find else 'settlement_date', 20)
    icon('x', 1168, 232)
    action(1222, 216, 168, 'Search' if find else 'Map change', True, h=52)
    t(50, 320, 'Sort by', 16, 'sub')
    select(118, 295, 195, 'Code first' if scoped else 'Best match')
    action(327, 295, 135, 'Filter  (1)' if find else 'Filter', glyph='filter', h=38)
    changed = name == 'browser-changes'
    dot(545, 314, 'gold' if changed else 'teal')
    t(562, 320, 'Indexed 2 min ago   ·   3 changes detected   ·   4 sources verified' if changed else
      'Index current    ·    2 sources verified' if find else 'Index current    ·    4 sources verified',
      16, 'gold' if changed else 'sub')
    action(1163, 294, 227, 'Preview 2 citations' if find else 'Preview 4 citations', True, 'copy')
    if scoped:
        payout_results()
        return
    if find:
        badge(50, 356, 'Only .xlsx   ×', 133, 'sub')
        link(485, 376, 'Clear filters')
        note(50, 402, 545, 'This filter hides code and other documents.', True)
        hits = [
            ('Payments.xlsx', 'Payouts!D18', 'Settlement date: the date the bank posts the payout.'),
            ('Requirements.xlsx', 'Definitions!B27', 'PAY-1047   ·   Report the settlement date in UTC.')
        ]
        for i, (file, addr, text) in enumerate(hits):
            y = 470+132*i
            box(50, y, 545, 116, 'tint' if not i else 'panel', 9, 'teal' if not i else 'line')
            icon('table', 70, y+19, 'teal', 22)
            t(105, y+37, file, 18, 'ink', 600)
            code(422, y+37, addr, 16, 'teal')
            t(70, y+72, text, 16)
            t(70, y+99, 'Specs', 15, 'sub')
            icon('check', 548, y+78, 'teal')
        t(50, 768, '2 matches in 2 workbooks', 16, 'sub')
    else:
        for i, (glyph, role, path, reason, root, color) in enumerate(RESULTS):
            active = i == int(sheet)
            y = 355+i*121
            box(50, y, 545, 110, 'tint' if active else 'panel', 9,
                'teal' if active else 'line', 1.6 if active else 1)
            icon(glyph, 70, y+17, color, 22)
            t(105, y+35, role, 18, color, 600)
            t(573, y+35, path, 16, 'ink', 400, 'end', True)
            t(70, y+67, reason, 17)
            t(70, y+93, root+'    ·    '+BASIS[i], 15, 'sub', 600)
            icon('check', 548, y+74, 'teal')
        link(50, 881, 'More results', 'plus')
        t(392, 881, 'Per page', 16, 'sub')
        select(478, 855, 117, '4')
    card(621, 355, 769, 538)
    icon('table' if sheet else 'code', 649, 382, 'teal', 25)
    t(690, 402, 'Payments.xlsx' if sheet else 'csv.rs', 23, 'ink', 600)
    badge(1243, 378, 'Read only', 116, 'sub')
    t(650, 438, 'Specs   /   Payouts   /   D18     ·     Revision 73be801' if sheet else
      'Exporter   /   src   /   csv.rs     ·     Revision 8ab71e2', 16, 'sub')
    rule(622, 460, 767)
    if sheet:
        code(649, 502, 'D18', 18, 'teal')
        t(720, 502, 'Settlement date: the date the bank posts the payout.', 17)
        box(650, 527, 710, 186, 'bg', 5, 'line')
        box(651, 565, 708, 147, 'panel')
        box(651, 565, 54, 147, 'bg')
        for x in [705, 829]:
            box(x, 528, 1, 185, 'line')
        for i in range(3):
            rule(651, 565+49*i, 708)
            t(677, 596+49*i, i+17, 16, 'teal' if i == 1 else 'sub', 600, 'middle')
        t(766, 553, 'C', 16, 'sub', 600)
        t(1093, 553, 'D', 16, 'teal', 600)
        box(830, 614, 529, 49, 'tint', 0, 'teal', 2)
        t(720, 645, 'Field', 17)
        t(845, 645, 'Settlement date: the date the bank posts the payout.', 17)
        box(1355, 659, 8, 8, 'teal')
        if find:
            t(650, 764, 'Match in worksheet text', 17, 'sub', 600)
        else:
            link(650, 764, 'Referenced by  src/csv.rs:84', 'code')
    else:
        box(646, 481, 719, 239, 'editor', 7, 'line')
        lines = [
            '// This function does not read that cell.',
            '// Column order is id, submission date, amount.',
            'let settlement_date = payout.submitted_at.date();',
            'row.push(payout.id.to_string());',
            'row.push(payout.submitted_at.date().to_string());',
            '// Lines 88-89 are the id and the submission date.',
            '// The amount column follows this excerpt.'
        ]
        for i, text in enumerate(lines):
            y = 513+i*31
            if i in [2, 3, 4]:
                box(647, y-22, 717, 31, 'tint')
                box(647, y-22, 3, 31, 'teal')
            code(669, y, str(i+85), 16, 'sub')
            code(720, y, text, 17, 'sub' if text.startswith('//') else 'ink')
        link(650, 764, 'Compare with Payouts!D18', 'table')
    rule(622, 798, 767)
    link(649, 852, 'Copy location', 'copy')
    action(1158, 824, 202, 'Open original', glyph='open', h=43)
    if changed:
        icon('warn', 51, 912, 'gold', 20)
        t(82, 928, 'New files may be missing from these results. Refresh the index to include the latest saved changes.', 16, 'gold', 600)
    elif not find:
        icon('warn', 51, 912, 'gold', 20)
        t(82, 928, 'Compatibility with the importer is still open. No tests ran.', 16, 'gold', 600)
    t(1389, 928, 'Nothing sent', 15, 'sub', 400, 'end')



def browser_help(name):
    browser('Help')
    search = name == 'browser-help-search'
    article = name == 'browser-help-topic'
    migration = name == 'browser-migration'
    skills = name == 'browser-help-skills'
    t(68, 183, 'AIRK Help', 32, 'ink', 700)
    badge(252, 158, '1.10.0', 82, 'sub')
    box(462, 143, 747, 56, 'panel', 8, 'teal' if search else 'line')
    icon('search', 481, 160, 'teal', 23)
    t(520, 178, '1.9 commands' if migration else 'exclude markdown files' if search or article else
      'Search guides, commands and examples', 18, 'ink' if search or article or migration else 'sub')
    if search or article or migration:
        icon('x', 1170, 161)
    action(1223, 143, 146, 'Search Help', True, h=56)
    t(462, 228, 'Searches the installed manual only. Project files stay private.', 16, 'sub')
    topics = [('folder', 'Getting started'), ('refresh', 'Indexing'), ('search', 'Searching'),
              ('branch', 'Architecture'), ('table', 'Requirements'), ('code', 'CLI and scripting'),
              ('server', 'MCP tools'), ('user', 'Agent setup'), ('box', 'Skills'), ('warn', 'Troubleshooting')]
    card(68, 266, 340, 622)
    for i, (glyph, label) in enumerate([('book', 'Help home')]+topics):
        y = 284+53*i
        selected = i == 9 if skills else i == 6 if migration else (article and i == 3) or (not search and not article and not i)
        if selected:
            box(81, y, 314, 45, 'tint', 6)
        icon(glyph, 101, y+12, 'teal' if selected else 'sub', 21)
        t(142, y+29, label, 17, 'teal' if selected else 'ink', 600 if selected else 400)
    if skills:
        link(462, 295, 'Skills    /    Plan and verify')
        card(462, 321, 907, 567)
        t(495, 377, 'Review a change', 27, 'ink', 700)
        badge(1091, 351, 'Use without installing', 245)
        t(496, 416, 'Give your agent a diff or permission to inspect it. One agent can follow this guide.', 17, 'sub')
        for i, (heading, detail) in enumerate([
                ('Establish what changed', 'Find the requirement and compare it with the change. Flag missing inputs.'),
                ('Follow both sides', 'Map the changed symbols, then open callers and tests beyond the diff.'),
                ('Challenge each finding', 'Look for contrary evidence. Cite the impact and list any untested cases.')]):
            y = 460+i*77
            dot(514, y+8, 'tint', 17)
            t(514, y+14, i+1, 16, 'teal', 600, 'middle')
            t(549, y+13, heading, 18, 'ink', 600)
            t(549, y+42, detail, 16, 'sub')
        box(495, 705, 841, 80, 'bg', 7)
        t(513, 738, 'Ask AIRK for its Review guide. Check my payout change for missed consumers.', 17)
        t(513, 766, 'Cite what you checked. Leave my files alone.', 17)
        icon('copy', 1287, 734, 'teal')
        action(495, 812, 190, 'Copy guide', True, 'copy', 44)
        link(719, 840, 'Copy prompt', 'copy')
        link(1143, 840, 'View all skills', 'grid')
    elif migration:
        link(462, 295, 'CLI and scripting   /   Upgrade guide')
        card(462, 321, 907, 567)
        t(494, 377, 'Moving your scripts to 1.10', 28, 'ink', 700)
        t(494, 416, 'Use overview for the repository map. Give map a target to explore a change.', 17, 'sub')
        for x, label in [(495, 'AIRK 1.9'), (882, 'AIRK 1.10')]:
            t(x, 479, label, 16, 'sub', 600)
        for i, (old, new) in enumerate([
                ('airk map', 'airk overview'),
                ('airk find PAY-1047', 'airk search PAY-1047'),
                ('airk workbench --web', 'airk open workbench'),
                ('airk admin url', 'airk open admin --url')]):
            y = 498+56*i
            rule(494, y, 842)
            code(494, y+35, old, 18)
            icon('arrow', 797, y+19, 'sub', 18)
            code(882, y+35, new, 18, 'teal')
            icon('copy', 1302, y+19, 'teal', 18)
        note(493, 737, 841, 'Retired syntax stops with exit 2. Check command help before rerunning a script.', True)
        link(494, 841, 'Review JSON and exit codes', 'book')
        link(1129, 841, 'Map a change', 'branch')
    elif article:
        link(462, 295, 'Search results   /   Searching')
        card(462, 321, 907, 567)
        t(494, 381, 'Exclude Markdown from a search', 28, 'ink', 700)
        t(494, 424, 'This hides matching files for one search. It leaves the index unchanged.', 18, 'sub')
        rule(494, 455, 840)
        t(494, 500, 'In Workbench', 21, 'ink', 600)
        for i, text in enumerate(['Open Filter and set File types to Exclude.',
                                  'Enter .md and .mdx, then choose Apply filters.',
                                  'Select Clear filters to bring those results back.']):
            dot(510, 538+i*42, 'tint', 14)
            t(510, 543+i*42, i+1, 15, 'teal', 600, 'middle')
            t(540, 544+i*42, text, 17)
        t(494, 689, 'In a terminal', 21, 'ink', 600)
        box(494, 710, 840, 62, 'bg', 7, 'line')
        code(514, 748, 'rk search "settlement date" --exclude-ext .md --exclude-ext .mdx', 17)
        icon('copy', 1290, 730, 'teal', 22)
        link(494, 840, 'Related guide   ·   Index exclusions', 'book')
        action(1121, 812, 213, 'Open Workbench', True, 'open', 43)
    elif search:
        t(462, 305, '3 results for “exclude markdown files”', 26, 'ink', 600)
        for i, (section, label, detail) in enumerate([
                ('Searching', 'Exclude Markdown from a search', 'Hide .md and .mdx files with Filter, or use --exclude-ext in the CLI.'),
                ('CLI and scripting', 'Search by file type', 'Use --ext to include file types and --exclude-ext to skip them.'),
                ('Indexing', 'Exclude files from an index', 'Change what AIRK indexes for a folder. This affects future searches.')]):
            y = 335+158*i
            card(462, y, 907, 140)
            t(491, y+34, section, 16, 'sub', 600)
            t(491, y+76, label, 22, 'teal', 600)
            t(491, y+111, detail, 17)
            icon('right', 1311, y+55, 'teal', 25)
        code(466, 864, 'rk help "exclude markdown files"', 17, 'sub')
        link(1196, 864, 'Clear search', 'x')
    else:
        t(462, 303, 'Start here', 26, 'ink', 600)
        for i, (glyph, label, first, second) in enumerate([
                ('folder', 'Index a folder', 'Review its location, exclusions', 'and private storage.'),
                ('search', 'Find a requirement', 'Go from a phrase to the exact', 'heading, slide or cell.'),
                ('branch', 'Map a change', 'Follow a symbol to consumers,', 'tests and contracts.')]):
            x = 462+i*308
            card(x, 330, 290, 207)
            box(x+22, 352, 42, 42, 'tint', 9)
            icon(glyph, x+31, 361, 'teal', 24)
            icon('right', x+246, 361, 'teal')
            t(x+22, 437, label, 21, 'ink', 600)
            t(x+22, 475, first, 16, 'sub')
            t(x+22, 501, second, 16, 'sub')
        t(462, 600, 'Common questions', 23, 'ink', 600)
        card(462, 625, 907, 263)
        for i, (question, section) in enumerate([
                ('How do I hide Markdown files?', 'Searching'),
                ('Why does a citation look stale?', 'Troubleshooting'),
                ('How do I connect my coding agent?', 'Agent setup'),
                ('Can I use AIRK in a script?', 'CLI and scripting')]):
            y = 665+i*65
            if i:
                rule(488, y-40, 850)
            t(488, y, question, 18, 'ink', 600)
            t(1283, y, section, 16, 'sub', 400, 'end')
            icon('right', 1312, y-17, 'teal')
    t(69, 929, 'Available offline', 16, 'sub', 600)
    t(1366, 929, 'Terminal help    ·    rk help', 16, 'sub', 400, 'end')


def browser_admin():
    browser('Admin')
    t(109, 193, 'Admin', 32, 'ink', 700)
    for label, x in [('Folders', 110), ('Groups', 236), ('Diagnostics', 362), ('Agent setup', 539)]:
        t(x, 257, label, 18, 'teal' if x == 110 else 'sub', 600)
    rule(110, 277, 1220)
    box(110, 274, 64, 4, 'teal', 2)
    card(110, 324, 1220, 430)
    box(683, 384, 74, 74, 'tint', 19)
    icon('folder', 699, 400, 'teal', 42)
    t(720, 511, 'Add your first folder', 28, 'ink', 700, 'middle')
    t(720, 556, 'Review the location, exclusions and private storage before indexing.', 18, 'sub', 400, 'middle')
    t(720, 586, 'New folders stay off for MCP until you enable them.', 18, 'sub', 400, 'middle')
    action(611, 633, 218, 'Add folder', True, 'plus', 51)
    link(110, 826, 'Getting started', 'book')
    t(1330, 826, 'Watching and sign-in startup are off.', 16, 'sub', 400, 'end')


# These locations use the synthetic Payments investigation throughout.
BRIEF = [
    ('code', 'Exporter', 'Rust writer', 'src/csv.rs:89', 'teal'),
    ('table', 'Specs', 'Field definition', 'Payments.xlsx · Payouts!D18', 'blue'),
    ('test', 'Importer', 'Rust fixture', 'tests/payout.rs:31', 'violet'),
]


def panel_overview():
    t(865, 253, 'Payments', 28, 'ink', 700)
    link(1239, 253, 'Copy briefing', 'copy')
    dot(870, 284)
    t(885, 290, 'Index current   ·   3 folders   ·   Rust and Python', 16, 'sub')
    card(864, 319, 552, 342)
    t(885, 361, 'Start here', 20, 'ink', 600)
    for i, (glyph, folder, label, path, color) in enumerate(BRIEF):
        y = 383+i*90
        rule(884, y, 512)
        icon(glyph, 885, y+24, color, 23)
        t(926, y+35, folder+'    ·    '+label, 17, 'ink', 600)
        code(926, y+65, path, 16, 'sub')
        icon('open', 1368, y+32, 'sub', 18)
    t(865, 706, 'CSV v1   ·   Possible consumer', 18, 'ink', 600)
    badge(1298, 684, 'Inferred', 110, 'gold')
    t(865, 744, 'The importer fixture expects submission date in column two.', 17)
    t(865, 777, 'No end-to-end check found. No tests ran.', 16, 'sub')
    link(865, 822, 'Inspect relationship', 'branch')
    rule(865, 850, 550)
    action(865, 870, 253, 'Map settlement_date', True, h=43)
    link(1215, 897, 'Explore tests', 'test')


def browser_overview():
    dot(863, 242)
    t(877, 248, 'Index current   ·   3 folders', 16, 'sub')
    action(1156, 218, 234, 'Copy briefing', True, 'copy', 47)
    for i, (glyph, name, value, hint, color) in enumerate([
            ('code', 'Languages', 'Rust and Python', 'Writer, checks and fixtures', 'teal'),
            ('branch', 'Interface', 'CSV v1', '3 columns in the export', 'blue'),
            ('table', 'Requirements', 'Payments.xlsx', 'Payouts worksheet', 'teal'),
            ('test', 'Tests', '2 test files', 'No tests ran', 'violet')]):
        x = 50+i*340
        card(x, 304, 320, 144)
        icon(glyph, x+22, 326, color, 21)
        t(x+56, 343, name, 16, color, 600)
        t(x+22, 388, value, 24, 'ink', 600)
        t(x+22, 421, hint, 16, 'sub')
    card(50, 472, 757, 410)
    t(78, 520, 'Start here', 23, 'ink', 600)
    t(78, 551, 'Open an indexed location to inspect the original evidence.', 16, 'sub')
    for i, (glyph, folder, label, path, color) in enumerate(BRIEF):
        y = 578+i*94
        rule(78, y, 701)
        icon(glyph, 80, y+31, color, 24)
        t(121, y+39, folder, 18, 'ink', 600)
        t(121, y+66, label, 16, 'sub')
        code(362, y+50, path, 17)
        icon('open', 746, y+31, 'sub', 20)
    card(831, 472, 559, 410)
    t(861, 520, 'Who reads this export?', 23, 'ink', 600)
    badge(1250, 497, 'Inferred', 110, 'gold')
    for x, label, detail in [(861, 'Exporter', 'Writer'), (1150, 'Importer', 'Test fixture')]:
        box(x, 560, 209, 88, 'bg', 8, 'line')
        t(x+20, 596, label, 18, 'ink', 600)
        t(x+20, 625, detail, 16, 'sub')
    box(1070, 603, 68, 2, 'teal')
    icon('arrow', 1128, 592, 'teal', 24)
    t(861, 696, 'Both sides use submission date in column two.', 17)
    t(861, 728, 'The workbook specifies the bank posting date.', 17)
    t(861, 767, 'No end-to-end check found.', 16, 'gold', 600)
    action(861, 804, 237, 'Map settlement_date', True, h=45)
    link(1143, 832, 'Inspect both ends', 'branch')
    t(50, 923, 'No build manifests found. Build targets and deployment are unknown.', 16, 'sub')


def radio(x, y, text, selected=False):
    dot(x+10, y, 'teal' if selected else 'faint', 10)
    dot(x+10, y, 'panel', 8)
    if selected:
        dot(x+10, y, 'teal', 5)
    t(x+34, y+6, text, 17, 'ink', 600 if selected else 400)


def native_setup(migrate):
    box(0, 0, 1440, 960, 'dim')
    box(187, 57, 1084, 865, 'line', 18)
    card(178, 47, 1084, 865)
    box(178, 47, 1084, 79, '112e3b', 11)
    box(178, 111, 1084, 15, '112e3b')
    mark(217, 73, '78e1c4')
    t(262, 94, 'AIRK Setup', 22, 'ffffff', 700)
    t(1190, 94, 'Windows   /   1.10.0', 16, 'd7e2e8', anchor='end')
    icon('x', 1212, 77, 'd7e2e8')
    if migrate:
        title(226, 197, 'Review the upgrade from 1.9', 'Keep folders and groups. Review MCP availability before sharing rebuilt indexes.')
        for i, (glyph, heading, desc, desc2) in enumerate([
                ('folder', 'Your library', '3 indexed folders and 1 group. Source files stay untouched.',
                 'MCP stays off until you review each folder in Admin.'),
                ('box', 'Removed in 1.10', 'Model downloads, vector search, reranking and PDF indexing.',
                 'Agent turns end. You can still read and export old records.'),
                ('refresh', 'Rebuild and rollback', 'Keep the previous programs, indexes and models for rollback.',
                 'Review any cleanup separately after you verify the new index.')]):
            y = 267+i*123
            rule(226, y, 988)
            icon(glyph, 228, y+33, 'teal', 25)
            t(271, y+53, heading, 18, 'ink', 600)
            t(520, y+48, desc, 17)
            t(520, y+81, desc2, 16, 'sub')
        box(226, 641, 988, 74, 'warm', 8)
        icon('warn', 247, 666, 'gold', 23)
        t(288, 686, 'Estimated extra space   1.2 GB', 18, 'gold', 600)
        t(1187, 686, 'Existing service will stop during the switch.', 16, 'gold', anchor='end')
        check(227, 753, 'I approve rebuilding these indexes and retaining the previous installation for rollback.')
    else:
        title(226, 197, 'Choose a command shortcut', 'The local service and command line work with or without VS Code.')
        box(226, 274, 988, 127, 'bg', 8, 'line')
        icon('box', 252, 310, 'teal', 38)
        t(319, 319, 'AIRK service and CLI', 20, 'ink', 600)
        code(319, 359, r'C:\Users\Alex\AppData\Local\AIRK', 17, 'sub')
        badge(1007, 316, 'Publisher verified', 180)
        t(227, 453, 'Command line', 18, 'ink', 600)
        code(496, 453, 'airk', 19)
        t(647, 453, 'Always installed', 16, 'sub')
        rule(226, 484, 988)
        t(227, 535, 'Shortcut', 18, 'ink', 600)
        radio(496, 529, 'rk', True)
        badge(641, 515, 'Available', 106)
        radio(496, 595, 'Custom name')
        box(681, 573, 255, 44, 'bg', 6, 'line')
        t(699, 601, 'Enter a name', 16, 'sub')
        radio(496, 662, 'No shortcut')
        note(226, 724, 988, 'After setup, open a new terminal and run rk version or airk version.')
    rule(179, 804, 1082)
    link(228, 867, 'Review folders and settings' if migrate else 'Installation details', 'file')
    action(812, 838, 143, 'Cancel', h=46)
    action(971, 838, 242, 'Upgrade and rebuild' if migrate else 'Install', True, h=46)


def skill_review(conflict):
    app('Agent setup')
    link(108, 124, 'Agent setup    /    Codex    /    AIRK skills')
    title(108, 182, 'Review skill installation', 'Only the changes listed here will be applied to your personal folder.')
    badge(1154, 157, 'AIRK 1.10.0', 176, 'sub')
    card(108, 251, 1224, 112)
    icon('folder', 139, 288, 'teal', 27)
    code(187, 296, '~/.agents/skills/', 20)
    t(187, 328, 'Other clients on this computer may also discover these skills.', 16, 'sub')
    link(1070, 310, 'View package files', 'file')
    card(108, 386, 776, 388)
    t(139, 438, '11 selected', 22, 'ink', 600)
    link(693, 436, 'Edit selection')
    for i, (head, glyph, items) in enumerate(SKILL_GROUPS):
        y = 466+i*99
        rule(139, y, 710)
        icon(glyph, 142, y+23, 'teal', 21)
        t(178, y+39, head, 17, 'ink', 600)
        t(178, y+70, '   ·   '.join(item[0] for item in items), 16, 'sub')
        t(848, y+39, str(len(items))+' skills', 16, 'sub', 400, 'end')
    card(906, 386, 426, 388)
    t(938, 438, 'Changes', 22, 'ink', 600)
    for i, (label, amount) in enumerate([('Install', 8 if conflict else 11),
                                        ('Already current', 2 if conflict else 0),
                                        ('Keep local edits', 1 if conflict else 0)]):
        y = 468+i*47
        rule(938, y, 362)
        t(938, y+30, label, 17)
        t(1298, y+30, amount, 18, 'teal' if not i else 'gold' if conflict and i == 2 else 'sub', 600, 'end')
    if conflict:
        box(930, 626, 377, 123, 'warm', 8)
        icon('warn', 949, 644, 'gold', 20)
        t(982, 661, 'Navigate has local edits.', 16, 'gold', 600)
        t(949, 695, 'Map change and Requirements match.', 16, 'sub')
        link(949, 729, 'Compare files', 'file')
    else:
        box(930, 626, 377, 123, 'tint', 8)
        icon('check', 949, 646, 'teal', 20)
        t(982, 663, 'Verified local package', 17, 'teal', 600)
        t(949, 699, 'No existing files will change.', 16, 'sub')
        t(949, 726, 'No download required.', 16, 'sub')
    rule(108, 817, 1224)
    t(108, 878, 'Your local copy of Navigate will stay in place.' if conflict else
      'MCP access and your project files stay unchanged.', 17, 'sub')
    link(984, 878, 'Cancel')
    action(1091, 847, 241, 'Install 8' if conflict else 'Install 11', True, 'check', 48)


def skills_installed():
    app('Agent setup')
    link(108, 124, 'Agent setup    /    Codex    /    AIRK skills')
    box(108, 170, 1224, 140, 'tint', 11)
    dot(170, 238, 'primary', 30)
    icon('check', 154, 222, 'on', 32)
    t(228, 228, '11 skills installed', 28, 'ink', 700)
    code(228, 267, '~/.agents/skills/', 18, 'sub')
    link(1111, 247, 'View files', 'folder')
    card(108, 340, 1224, 433)
    t(144, 397, 'Try Review in Codex', 23, 'ink', 600)
    t(144, 437, 'Open a new session and check the skill list. Then try this example with the Payments group.', 17, 'sub')
    box(144, 467, 1152, 95, 'bg', 8)
    t(165, 505, 'Use airk-review to check my payout export change. Look for a consumer my diff missed.', 18)
    t(165, 537, 'Cite both ends and tell me what still needs a test. Leave my files alone.', 18)
    icon('copy', 1245, 503, 'teal', 23)
    for i, (label, result) in enumerate([('Package files', '11 verified'), ('Client discovery', 'Check in Codex'),
                                         ('Retrieval with Review', 'Not yet tested')]):
        y = 595+i*52
        rule(144, y, 1152)
        t(145, y+33, label, 17)
        t(1294, y+33, result, 17, 'sub' if i else 'teal', 600, 'end')
    link(109, 849, 'Check for updates', 'refresh')
    link(341, 849, 'Review removal')
    action(1143, 818, 189, 'Done', True, h=48)
    t(108, 904, 'AIRK leaves personal skills in place when you disconnect or upgrade.', 16, 'sub')


def startup(blocked):
    app('Agent setup')
    title(111, 142, 'Keep AIRK available to your agent', 'Choose when to run the local service. You can change this later in Diagnostics.')
    card(111, 213, 555, 586)
    t(144, 267, 'Service startup', 23, 'ink', 600)
    radio(144, 321, 'Start AIRK when I sign in', not blocked)
    t(178, 361, 'Available after sign-in on this computer.', 16, 'sub')
    radio(144, 420, 'Start AIRK manually', blocked)
    t(178, 460, 'Start it from Admin or run airk service start.', 16, 'sub')
    rule(144, 506, 488)
    t(144, 563, 'Keep running for agents', 18, 'ink', 600)
    toggle(579, 543, True)
    t(144, 603, 'Keep the service available between requests.', 16, 'sub')
    t(144, 634, 'An agent cannot wake a stopped service.', 16, 'sub')
    box(144, 689, 486, 71, 'bg', 7)
    icon('server', 165, 714, 'teal', 22)
    t(202, 730, 'Local only. No model or subscription needed.', 16, 'sub')
    card(689, 213, 641, 586)
    t(721, 267, 'Test connection', 23, 'ink', 600)
    badge(1142, 242, 'Needs review' if blocked else 'Verified', 152, 'gold' if blocked else 'teal')
    t(721, 309, 'Codex    /    Default search location' if blocked else
      'Codex    /    Payments    /    3 indexed folders', 17, 'sub')
    for i, (label, success) in enumerate([
            ('Local service', 'Running'), ('Endpoint', 'Matched'), ('Default search location', 'Available'),
            ('Index', 'Ready'), ('Read a citation', 'csv.rs:89')]):
        y = 345+56*i
        gap = blocked and i >= 2
        rule(721, y, 576)
        t(721, y+35, label, 17)
        text = ('Group unavailable' if i == 2 else 'Skipped') if gap else success
        color = ('gold' if i == 2 else 'faint') if gap else 'teal'
        t(1255, y+35, text, 16, color, 600, 'end')
        if not gap or i == 2:
            icon('warn' if gap else 'check', 1274, y+19, color)
    if blocked:
        t(721, 665, 'Check the default and shared folders. No wider search ran.', 16, 'gold')
        link(721, 741, 'Review shared availability', 'grid')
    else:
        t(721, 665, 'Read verified in Payments. No skill installation required.', 16, 'sub')
        link(721, 741, 'View optional skills', 'book')
    action(1120, 713, 174, 'Test again', glyph='refresh', h=45)
    link(113, 864, 'Back to Agent setup')
    action(1080, 835, 250, 'Save startup settings', True, h=46)


def brief_console():
    code(60, 126, r'PS D:\work>', 22, 'sub')
    code(220, 126, 'rk overview --brief --in group:Payments', 22, 'teal')
    t(60, 216, 'Payments', 32, 'ink', 600, mono=True)
    code(286, 213, '3 indexed folders    /    Index current    /    Sources verified', 20, 'sub')
    rule(60, 251, 1310)
    for i, (label, first, second) in enumerate([
            ('STACK', 'Rust and Python. Build targets unknown.', 'CSV v1   /   3 columns'),
            ('START HERE', 'Exporter   src/csv.rs:89                             8ab71e2',
             'Specs      Payments.xlsx · Payouts!D18              73be801'),
            ('TESTS', 'Exporter   checks/test_csv_export.py:27             8ab71e2',
             'Importer   tests/payout.rs:31                       35c80bd'),
            ('INFERRED', 'The importer fixture may depend on column two.',
             'No end-to-end check found. No tests ran.')]):
        y = 321+i*115
        code(60, y, label, 21, 'teal' if i != 3 else 'gold')
        code(289, y, first, 21)
        code(289, y+40, second, 21, 'sub')
    rule(60, 764, 1310)
    code(60, 826, 'Next    rk map settlement_date --in group:Payments', 21, 'teal')
    code(60, 904, r'PS D:\work>', 22, 'sub')
    box(220, 882, 12, 26, 'teal')


def pilot(saved):
    browser('Workbench')
    t(70, 185, 'Workbench', 31, 'ink', 700)
    badge(291, 159, 'Pilot concept', 147, 'gold')
    link(1136, 180, 'Back to results')
    card(70, 236, 1300, 622)
    title(112, 307, 'Save a search' if saved else 'Review selected changes',
          'Reuse a question, locations, filters and order.' if saved else
          'Choose saved paths to check for likely consumers, requirements and tests.')
    rule(112, 379, 1216)
    if saved:
        for i, (label, text) in enumerate([
                ('Search name', 'Payment requirements'), ('Query', 'settlement date'),
                ('Where', 'Payouts    ·    Saved group'), ('File types', '.xlsx   +   .docx'),
                ('Sort by', 'Documents first')]):
            y = 408+67*i
            t(113, y+28, label, 17, 'sub', 600)
            box(285, y, 495, 44, 'panel', 6, 'teal' if not i else 'line')
            t(302, y+28, text, 17)
            if i > 1:
                icon('down', 744, y+12)
        box(842, 408, 484, 284, 'bg', 9)
        t(874, 458, 'Run again', 22, 'ink', 600)
        t(874, 501, 'Recheck locations and access each time.', 17)
        t(874, 534, 'No results or source excerpts are saved.', 17)
        code(874, 600, 'rk search --saved "Payment requirements"', 17, 'teal')
        link(874, 656, 'Copy CLI command', 'copy')
    else:
        where(112, 409, 546, 'Payments   ·   3 folders')
        link(113, 502, 'Load path list', 'file')
        for i, label in enumerate(['Exporter:src/csv.rs', 'Exporter:docs/export.md']):
            check(115, 538+i*50, label)
        code(112, 716, 'rk map --paths changed-files.txt --in group:Payments', 17, 'teal')
        box(746, 402, 580, 332, 'bg', 9)
        t(774, 446, 'Review checklist', 22, 'ink', 600)
        for i, (tag, text) in enumerate([
                ('Documented', 'Check Payouts!D18 against the writer.'),
                ('Inferred', 'Inspect the importer fixture at line 31.'),
                ('Unknown', 'Does the importer accept the new row?')]):
            t(774, 502+54*i, tag, 16, 'teal' if i == 0 else 'gold', 600)
            t(910, 502+54*i, text, 16)
        t(774, 685, 'Two paths checked. No tests ran.', 16, 'sub')
    rule(112, 756, 1216)
    t(112, 816, 'For design review only. Outside the 1.10 release.', 16, 'gold', 600)
    action(966, 785, 133, 'Cancel', h=45)
    action(1117, 785, 209, 'Save search' if saved else 'Inspect evidence', True, h=45)


def browser_access():
    """Public read availability is common to every client. Defaults stay in Agent setup."""
    browser('Admin')
    t(110, 181, 'Admin', 32, 'ink', 700)
    for label, x in [('Folders', 110), ('Groups', 236), ('Diagnostics', 362), ('Agent setup', 539)]:
        t(x, 238, label, 18, 'teal' if x == 110 else 'sub', 600)
    rule(110, 258, 1220)
    box(110, 255, 64, 4, 'teal', 2)
    title(110, 319, 'Available to AI agents', 'Any local program that can reach the MCP or HTTP tools can read what you enable here.')
    link(1116, 318, 'Set client defaults', 'user')
    card(110, 393, 436, 392)
    t(140, 442, 'Indexed folders', 21, 'ink', 600)
    for i, (name, path) in enumerate([('Work', r'D:\work'), ('Personal', r'D:\personal')]):
        y = 467 + i*104
        if not i:
            box(122, y, 412, 96, 'tint', 8)
        icon('folder', 142, y+32, 'teal' if not i else 'sub', 25)
        t(184, y+39, name, 19, 'ink', 600)
        code(184, y+68, path, 16, 'sub')
        t(434, y+53, 'Off' if i else 'On', 16, 'sub' if i else 'teal', 600, 'end')
        toggle(457, y+35, not i)
    rule(140, 690, 376)
    t(140, 727, 'New folders start with MCP off.', 16, 'sub')
    t(140, 753, 'Your own Workbench stays unchanged.', 16, 'sub')
    card(570, 393, 760, 392)
    t(602, 442, 'Work', 22, 'ink', 700)
    badge(682, 421, 'All clients', 108)
    t(602, 483, 'All indexed content is available except the subfolders listed here.', 17, 'sub')
    rule(602, 516, 696)
    t(602, 563, 'Manage exceptions', 18, 'ink', 600)
    link(1118, 562, 'Add subfolder', 'plus')
    box(602, 589, 695, 64, 'bg', 7, 'line')
    icon('folder', 620, 610, 'sub', 22)
    code(657, 627, 'specs/Payments/Drafts', 17)
    badge(990, 607, 'Excluded', 98, 'gold')
    link(1199, 627, 'Remove')
    t(602, 704, 'Codex starts in Payouts. Other available locations remain selectable.', 16, 'sub')
    t(602, 741, 'Changing a group cannot override this exception.', 16, 'sub')
    note(110, 818, 820, 'Review sharing before saving. This changes future reads for all clients.', True)
    link(973, 848, 'Cancel')
    action(1076, 818, 254, 'Review changes', True, 'arrow', 48)


def skills_console():
    """One opt-in copy, one status check and an idempotent repeat."""
    for y, cmd in [(127, 'rk skills install codex --all'), (574, 'rk skills list --client codex'),
                   (782, 'rk skills install codex --all'), (921, '')]:
        code(60, y, r'PS D:\work>', 22, 'sub')
        code(225, y, cmd, 22, 'teal')
    code(60, 187, 'AIRK 1.10.0    /    11 skills    /    Verified local package', 21)
    code(60, 231, 'Destination    ~/.agents/skills/    (personal)', 20)
    code(60, 272, 'Other clients may discover skills in this folder.', 20, 'gold')
    rule(60, 304, 1315)
    code(60, 345, 'Navigate    Map change    Requirements    Plan    Review', 20)
    code(60, 384, 'Troubleshoot    Test    Decide    Issue    PR    Handoff', 20)
    code(60, 451, 'Install 11 new skills? [y/N] y', 21)
    code(60, 505, '11 installed    0 skipped    0 failed    MCP settings unchanged', 20, 'teal')
    code(60, 631, '11 current    0 updates    0 local changes', 21)
    code(60, 676, 'Check the skill list in Codex to verify discovery.', 20, 'sub')
    code(60, 717, 'For a one-time guide, run rk skills show airk-review --guide', 20, 'sub')
    code(60, 845, 'All 11 already current. No files changed.', 21, 'teal')


def access_console():
    """Show one atomic folder change followed by a separate client preference."""
    for y, cmd in [(125, 'rk folder edit Work --mcp on --mcp-exclude specs/Payments/Drafts'),
                   (383, 'rk mcp access list'),
                   (598, 'rk mcp connect codex --in group:Payouts'),
                   (796, 'rk mcp test codex'), (916, '')]:
        code(60, y, r'PS D:\work>', 22, 'sub')
        code(225, y, cmd, 22, 'teal')
    code(60, 183, 'Enable Work for every local MCP and HTTP tool caller?', 21)
    code(60, 224, 'Exclude          specs/Payments/Drafts and its subfolders', 20, 'gold')
    code(60, 265, 'Apply both changes? [y/N] y', 20)
    code(60, 312, 'Saved. Your index and Workbench searches are unchanged.', 20, 'sub')
    for x, label in [(60, 'Folder'), (365, 'MCP'), (535, 'Exceptions')]:
        code(x, 434, label, 19, 'sub')
    rule(60, 454, 1308)
    for i, (name, state, detail) in enumerate([('Work', 'On', 'specs/Payments/Drafts'), ('Personal', 'Off', '—')]):
        y = 493+i*41
        code(60, y, name, 21)
        code(365, y, state, 21, 'sub' if i else 'teal')
        code(535, y, detail, 21, 'sub' if i else 'ink')
    code(60, 652, 'Default search location    Payouts    /    1 repository + 1 folder', 20)
    code(60, 693, 'Codex can also select other locations enabled for MCP.', 20, 'sub')
    code(60, 734, 'Save client settings? [y/N] y', 20)
    code(60, 851, 'Verified    Payouts    /    PAY-1047    /    Requirements.xlsx    /    Definitions!B27', 20, 'teal')


# The six entries in each tuple follow the T15 catalog. Agent counts are
# independent observations. A folder can share calls with its siblings.
USAGE_TOOLS = ('Overview', 'Search', 'Read source', 'Map change', 'Related code', 'Help')
USAGE_ROWS = (
    ('Codex', (12, 81, 64, 13, 22, 4), 4, (
        ('Exporter', (10, 60, 40, 12, 17, 0), 3),
        ('Specs', (6, 39, 18, 3, 7, 0), 2),
        ('Importer', (4, 23, 6, 2, 5, 0), 1))),
    ('Claude Code', (8, 43, 35, 8, 12, 2), 2, (
        ('Exporter', (6, 28, 25, 6, 8, 0), 1),
        ('Importer', (3, 20, 8, 4, 5, 0), 1),
        ('Specs', (2, 10, 2, 0, 0, 0), 0))),
    ('Cursor', (3, 18, 12, 2, 5, 1), 0, (
        ('Specs', (2, 14, 9, 1, 2, 0), 0),
        ('Exporter', (2, 8, 3, 1, 3, 0), 0))),
    ('Other', (1, 5, 3, 0, 0, 1), 1, (
        ('Removed folder', (1, 5, 3, 0, 0, 0), 1),)),
)


def usage_appearance(x, y, narrow=False):
    # T12 hides the preference label at narrow widths, keeping both icons.
    preference = 'Follow editor' if narrow else 'Follow system'
    emit(f'<g role="img" aria-label="Appearance: {preference}"><title>Appearance: {preference}</title>')
    icon('sun', x, y-9, 'e9f3f5', 18)
    if not narrow:
        t(x+26, y+5, preference, 14, 'e9f3f5')
    icon('down', x+(26 if narrow else 121), y-7, 'e9f3f5', 14)
    emit('</g>')


def usage_shell(narrow, dark):
    if narrow:
        editor(1050)
        box(1050, 44, 390, 888, 'bg')
        box(1050, 44, 390, 44, 'shell')
        box(1050, 44, 204, 44, 'bg')
        box(1050, 44, 204, 3, 'blue')
        mark(1066, 56, 'teal', .66)
        t(1096, 72, 'AIRK Admin', 16)
        icon('x', 1222, 57, 'sub', 18)
        icon('pane', 1364, 57, 'sub', 18)
        icon('more', 1400, 57, 'sub', 18)
        box(1050, 88, 390, 84, '10242d')
        box(1050, 44, 1, 888, 'line')
        mark(1063, 99, 'teal', .8)
        t(1094, 117, 'AIRK', 19, 'ink', 700)
        dot(1208, 111)
        t(1220, 116, 'Local service running', 12)
        usage_appearance(1377, 111, narrow=True)
        for x, label in zip((1121, 1245, 1368), ('Workbench', 'Admin', 'Help')):
            t(x, 158, label, 14, 'teal' if label == 'Admin' else 'ink', 600, 'middle')
        box(1186, 169, 118, 3, 'teal')
        left, width, y, gap = 1064, 362, 214, 14
    else:
        box(0, 0, 1440, 960, 'bg')
        box(0, 0, 1440, 52, '10242d' if dark else '132f3a')
        mark(24, 14, '82e5ca', .84)
        t(57, 33, 'AIRK', 19, 'e9f3f5', 700)
        for x, label in ((142, 'Workbench'), (249, 'Admin'), (325, 'Help')):
            t(x, 32, label, 14, '82e5ca' if label == 'Admin' else 'e9f3f5', 600)
        box(235, 49, 70, 3, '82e5ca')
        dot(1099, 26, '82e5ca')
        t(1112, 31, 'Local service running', 13, 'e9f3f5')
        usage_appearance(1270, 26)
        left, width, y, gap = 132, 1176, 104, 34
    t(left, y, 'Admin', 26, 'ink', 700)
    rule(left, y+61, width)
    x = left
    for label, w in zip(('Folders', 'Groups', 'Diagnostics', 'Agent setup', 'Usage'), (49, 49, 76, 82, 42)):
        t(x, y+46, label, 14, 'teal' if label == 'Usage' else 'sub', 700)
        if label == 'Usage':
            box(x, y+59, w, 3, 'teal')
        x += w+gap


def usage_action(x, y, label, glyph):
    icon(glyph, x, y-13, 'teal', 16)
    t(x+23, y, label, 14, 'teal', 600)


def usage_period(x, y, month=False):
    box(x, y, 166, 36, 'dim', 6)
    active = 1 if month else 0
    box(x+2+active*78, y+2, 84 if month else 76, 32, 'panel', 5, 'line')
    for i, label in enumerate(('7 days', '30 days')):
        t(x+40+i*82, y+23, label, 14, 'teal' if i == active else 'sub', 700, 'middle')


def usage_select(x, y, w, selected):
    t(x, y+23, 'Folder', 14, 'sub', 600)
    box(x+53, y, w-53, 36, 'panel', 6, 'control')
    icon('folder', x+65, y+10, 'teal', 16)
    t(x+90, y+23, selected, 14)
    icon('down', x+w-28, y+9, 'sub', 18)


def usage_narrow():
    t(1064, 312, 'Agent tool calls', 20, 'ink', 700)
    usage_action(1064, 346, 'Refresh', 'refresh')
    usage_action(1170, 346, 'Copy as CSV', 'copy')
    usage_period(1064, 363)
    t(1426, 386, '15–21 Dec 2026 UTC', 13, 'sub', 400, 'end')
    usage_select(1064, 411, 362, 'All folders')
    t(1064, 474, '355 calls', 15, 'ink', 700)
    t(1140, 474, '·  7 failed', 14, 'gold', 600)
    t(1426, 474, 'Collapse all', 14, 'teal', 600, 'end')
    t(1064, 498, 'One call can appear in several folders. It counts', 14, 'sub')
    t(1064, 518, 'once for the agent.', 14, 'sub')
    box(1064, 533, 362, 386, 'panel', 8, 'line')
    for x, label in ((1078, 'Agent / folder'), (1258, 'Tools'), (1331, 'Calls ↓'), (1410, 'Failed')):
        t(x, 558, label, 13, 'sub', 700, 'start' if x == 1078 else 'end')
    y = 570
    agent, tools, failed, folders = USAGE_ROWS[0]
    for n, (label, values, errors) in enumerate(((agent, tools, failed), *folders)):
        if not n:
            box(1065, y, 360, 39, 'dim')
        rule(1065, y, 360)
        x = 1076 if not n else 1091
        icon('folder' if n else 'down', x, y+11, 'teal' if n else 'sub', 17)
        icon('down' if n == 1 else 'right', 1233, y+11, 'teal', 17)
        t(x+24, y+25, label, 14, 'teal' if n else 'ink', 600 if n else 700)
        t(1331, y+25, sum(values), 14, 'ink', 700 if not n else 400, 'end')
        t(1410, y+25, errors, 14, 'gold', 600, 'end')
        y += 39
        if n == 1:
            box(1065, y, 360, 192, 'bg')
            for tool, count, bad in zip(USAGE_TOOLS, values, (0, 2, 1, 0, 0, 0)):
                t(1130, y+21, tool, 14, 'sub')
                t(1331, y+21, count, 14, 'ink', 400, 'end')
                t(1410, y+21, bad, 14, 'gold' if bad else 'sub', 400, 'end')
                y += 32
    box(1432, 179, 5, 274, 'control', 2)


def usage_table(rows, filtered):
    ends = (524, 622, 749, 877, 1009, 1080, 1198, 1284)
    height = 42 + 36*len(rows) + (42 if filtered else 0)
    box(132, 332, 1176, height, 'panel', 8, 'line')
    t(154, 358, 'Agent' if filtered else 'Agent / folder', 13, 'sub', 700)
    for x, label in zip(ends, (*USAGE_TOOLS, 'Calls ↓', 'Failed')):
        t(x, 358, label, 13, 'sub', 700, 'end')
    y = 374
    for agent, label, values, failed in rows:
        total = agent and not filtered
        if total:
            box(133, y, 1174, 36, 'dim')
        rule(133, y, 1174)
        if total:
            icon('down', 152, y+9, 'sub', 18)
            t(180, y+23, label, 15, 'ink', 700)
        elif filtered:
            t(154, y+23, label, 14, 'ink', 600)
        else:
            removed = label == 'Removed folder'
            icon('folder', 181, y+10, 'sub' if removed else 'teal', 16)
            t(205, y+23, label, 14, 'sub' if removed else 'teal', 400 if removed else 600)
        for x, value in zip(ends, (*values, sum(values), failed)):
            weight = 700 if total or x == ends[-2] else 400
            color = 'sub' if not value else 'ink'
            if x == ends[-1] and failed:
                color, weight = 'gold', 600
                box(x-9, y+26, 9, 1, 'gold')
            t(x, y+23, value, 14, color, weight, 'end')
        y += 36
    box(1103, 333, 1, y-333, 'line')
    if filtered:
        rule(133, y, 1174)
        t(154, y+26, 'Exporter', 14, 'ink', 700)
        t(228, y+26, 'Available to AI agents', 14, 'sub')
        t(379, y+26, 'On', 14, 'teal', 700)
        usage_action(1146, y+26, 'Review sharing', 'folder')
    return 332+height


def usage(name):
    global palette
    dark = name.endswith('-dark')
    palette = dict(palette, bg='151b22' if dark else 'f3f7f8',
                   control='748797' if dark else '788d98',
                   warm='3a2f1e' if dark else 'fff1d8', gold='ffcb7d' if dark else '8a4b06',
                   bad='ffb3b5' if dark else 'a4262c', red='43262b' if dark else 'fde7e9')
    narrow = name == 'usage-narrow-dark'
    usage_shell(narrow, dark)
    if narrow:
        usage_narrow()
        return
    empty, error = name == 'usage-empty', name == 'usage-error-dark'
    unused, partial = name == 'usage-unused-dark', name == 'usage-partial'
    filtered = name == 'usage-folder'
    selected = 'Exporter' if filtered else 'Work' if unused else 'All folders'
    t(132, 204, 'Agent tool calls', 20, 'ink', 700)
    if not error:
        usage_action(1217 if empty or unused else 1072, 203, 'Refresh', 'refresh')
    if not (error or empty or unused):
        usage_action(1189, 203, 'Copy as CSV', 'copy')
    usage_period(132, 224, unused)
    usage_select(322, 224, 298, selected)
    if filtered or unused:
        t(642, 247, 'Clear filter', 14, 'teal', 600)
    dates = '19–21 Dec 2026 UTC' if partial or empty else '22 Nov–21 Dec 2026 UTC' if unused else '15–21 Dec 2026 UTC'
    if not error:
        t(1308, 247, ('3 days available  ·  ' if partial or empty else '')+dates, 14, 'sub', 400, 'end')
    rows = []
    for agent, tools, failed, folders in USAGE_ROWS:
        if filtered:
            rows += [(True, agent, counts, bad) for label, counts, bad in folders if label == selected]
        else:
            rows.append((True, agent, tools, failed))
            rows.extend((False, *folder) for folder in folders)
    if partial:
        rows = rows[:4]
        box(132, 276, 1176, 48, 'warm', 7)
        icon('warn', 147, 291, 'gold', 18)
        t(176, 305, 'AIRK could not save some counts. The numbers below may be low.', 14, 'gold', 600)
        usage_action(1186, 305, 'Diagnostics', 'server')
        emit('<g transform="translate(0 64)">')
    if error:
        box(132, 280, 1176, 60, 'red', 7)
        icon('warn', 148, 300, 'bad', 20)
        t(180, 315, 'AIRK could not read the call counts.', 14, 'bad', 700)
        usage_action(1182, 315, 'Try again', 'refresh')
        bottom = 340
    elif empty or unused:
        box(132, 280, 1176, 180 if unused else 208, 'panel', 8, 'line')
        box(155, 303, 40, 40, 'tint', 8)
        icon('folder' if unused else 'user', 164, 312, 'teal', 22)
        t(211, 320, 'No calls for Work' if unused else 'No agent calls yet', 18, 'ink', 700)
        if unused:
            t(211, 345, 'AIRK recorded no calls for this folder in the last 30 days.', 14, 'sub')
            t(211, 371, 'Available to AI agents', 14, 'sub')
            t(366, 371, 'Off', 14, 'ink', 700)
        else:
            t(211, 347, 'Share a folder with agents, then add AIRK to your agent in Agent setup.', 14, 'sub')
            t(211, 370, 'Calls appear here after the agent uses AIRK.', 14, 'sub')
        y = 391 if unused else 406
        box(211, y, 160, 36, 'teal', 6)
        t(291, y+23, 'Review sharing' if unused else 'Open Agent setup', 14, 'on', 600, 'middle')
        if not unused:
            usage_action(398, y+23, 'Agent setup guide', 'book')
        bottom = 460 if unused else 488
    else:
        calls = sum(sum(v) for top, _, v, _ in rows if top)
        failures = sum(f for top, _, _, f in rows if top)
        t(132, 305, f'{calls} calls', 16, 'ink', 700)
        t(213, 305, f'·  {failures} failed', 14, 'gold', 600)
        if filtered:
            t(314, 305, 'Only calls that used Exporter.', 14, 'sub')
        else:
            t(314, 305, 'One call can appear in several folders. It counts once for the agent.', 14, 'sub')
            t(1308, 305, 'Collapse all', 14, 'teal', 600, 'end')
        bottom = usage_table(rows, filtered)
    rule(132, bottom+22, 1176)
    usage_action(132, bottom+51, 'Agent setup', 'user')
    usage_action(271, bottom+51, 'Diagnostics', 'server')
    t(1308, bottom+51, 'Only agent calls to AIRK are counted. Counts stay on this computer for up to 30 days.', 13, 'sub', 400, 'end')
    if partial:
        emit('</g>')


VIEWS = {
    'Agent usage': 'usage-dark usage usage-narrow-dark usage-empty usage-folder usage-error-dark usage-unused-dark usage-partial',
    'Browser Admin': 'browser-admin browser-groups browser-access browser-skills browser-skills-dark',
    'Browser Help': 'browser-help browser-help-dark browser-help-search browser-help-topic browser-migration browser-help-skills',
    'Browser Workbench': 'browser-overview browser-changes browser-workbench browser-workbench-dark browser-sheet browser-find browser-locations browser-payouts browser-appearance',
    'Install and repair': 'install shortcut migration reuse stopped upgrade repair',
    'Folders and Admin': 'admin admin-dark admin-empty admin-groups',
    'Approve a folder': 'approve ambiguous excluded',
    'Service and diagnostics': 'diagnostics',
    'Agent integration and Help': 'agents agents-startup agents-blocked agents-install agents-conflict agents-installed agent-help',
    'Project overview': 'overview',
    'Workbench results': 'workbench workbench-light workbench-overview unknown refreshing narrow narrow-light locations appearance loading empty-results partial expired',
    'Sort and filter': 'filter sort categories',
    'Evidence inspection': 'evidence document slide',
    'Citation preview': 'citations copied',
    'Console': 'console console-locations console-brief console-access console-skills',
    'Pilot concepts': 'pilot-search pilot-paths'
}


def draw(name):
    global palette
    heading = next(label for label, names in VIEWS.items() if name in names.split())
    palette = DARK if (heading in ['Workbench results', 'Sort and filter', 'Citation preview', 'Console']
                       and name not in ('workbench-light', 'narrow-light')) or name.endswith('-dark') else LIGHT
    emit('<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="960" viewBox="0 0 1440 960" role="img" aria-labelledby="title desc">')
    emit(f'<title id="title">AIRK · {heading}</title>')
    emit(f'<desc id="desc">Proposed AIRK 1.10.0 interface, {name.replace("-", " ")} view. Illustrative data only.</desc>')
    if heading == 'Agent usage':
        usage(name)
    elif name in ('appearance', 'browser-appearance'):
        appearance(name == 'appearance')
    elif name in ('admin-groups', 'browser-groups'):
        groups(name == 'admin-groups')
    elif name == 'locations':
        locations()
    elif name == 'browser-locations':
        browser_locations()
    elif name in ('browser-skills', 'browser-skills-dark'):
        skill_catalog()
    elif name == 'browser-access':
        browser_access()
    elif heading == 'Browser Admin':
        browser_admin()
    elif heading == 'Browser Help':
        browser_help(name)
    elif heading == 'Browser Workbench':
        browser_workbench(name)
    elif name in ('shortcut', 'migration'):
        native_setup(name == 'migration')
    elif heading == 'Pilot concepts':
        pilot(name == 'pilot-search')
    elif heading == 'Install and repair':
        setup(name)
    elif name.startswith('admin'):
        admin(name == 'admin-empty')
    elif heading == 'Approve a folder':
        approve(name)
    elif name == 'diagnostics':
        diagnostics()
    elif name == 'agent-help':
        help_view()
    elif name in ('narrow', 'narrow-light'):
        narrow()
    elif name in ('agents-startup', 'agents-blocked'):
        startup(name == 'agents-blocked')
    elif name in ('agents-install', 'agents-conflict'):
        skill_review(name == 'agents-conflict')
    elif name == 'agents-installed':
        skills_installed()
    elif name == 'agents':
        agents()
    elif name == 'overview':
        overview()
    elif heading == 'Evidence inspection':
        inspect(name)
    elif heading == 'Citation preview':
        citations(name == 'copied')
    elif heading == 'Console':
        console(name == 'console-locations', name == 'console-brief', name == 'console-access', name == 'console-skills')
    else:
        workbench(name)
    emit('</svg>')
    sys.stdout.buffer.write(('\n'.join(out)+'\n').encode())


if __name__ == '__main__':
    if sys.argv[1] == '--list':
        print(' '.join(VIEWS.values()))
    else:
        draw(sys.argv[1])
