# SPDX-License-Identifier: Apache-2.0
# Render the Workbench console design plates. Run with PowerShell 7 on Windows.
[CmdletBinding()]
param([switch] $CheckOnly)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$mockups = Join-Path (Split-Path $PSScriptRoot) 'mockups'
$drawing = Get-Content -LiteralPath (Join-Path $mockups 'drawing.py') -Raw
$workCards = Get-Content -LiteralPath (Join-Path $mockups 'render.py') -Raw
$frame = Get-Content -LiteralPath (Join-Path $mockups 'build.py') -Raw
$palette = @{}
foreach ($entry in [regex]::Matches($frame, '(?m)^(?<name>[A-Z]+) = "(?<rgb>#[0-9A-F]{6})"')) {
    $palette['Frame' + $entry.Groups['name'].Value] = [Drawing.ColorTranslator]::FromHtml($entry.Groups['rgb'].Value)
}
foreach ($entry in [regex]::Matches($drawing, '(?m)^(?<name>[A-Z]+) = "(?<rgb>#[0-9A-F]{6})"')) {
    $palette[$entry.Groups['name'].Value] = [Drawing.ColorTranslator]::FromHtml($entry.Groups['rgb'].Value)
}
if (-not $workCards.Contains('#EAF5EE')) { throw "Missing Workbench result highlight" }
$palette.Highlight = [Drawing.ColorTranslator]::FromHtml('#EAF5EE')

$width = 1360
$height = 820
$left = 74
$right = 1286
$fonts = @{}
foreach ($size in @(16, 18, 20, 24, 34)) {
    $fonts[$size] = [Drawing.Font]::new('Consolas', $size, [Drawing.FontStyle]::Regular, [Drawing.GraphicsUnit]::Pixel)
}
if ($fonts[20].Name -ne 'Consolas') { throw 'Install the Windows Consolas font' }

function Tile($x, $y, $w, $h, $tone) {
    if ($x -lt 0 -or $y -lt 0 -or $x + $w -gt $width -or $y + $h -gt $height) {
        throw "Rectangle outside image at $x,$y"
    }
    if (-not $brushes.ContainsKey([string]$tone)) { throw "Unknown tile color [$tone] at $x,$y" }
    $graphics.FillRectangle($brushes[$tone], $x, $y, $w, $h)
}

function Text($x, $y, $value, $tone = 'INK', $size = 20, $end = $right) {
    $measured = $graphics.MeasureString($value, $fonts[$size], [int]::MaxValue, [Drawing.StringFormat]::GenericTypographic)
    if ($x + $measured.Width -gt $end -or $y + $measured.Height -gt $height) {
        throw "Text overflows at $x,$y [$end] $value"
    }
    $graphics.DrawString($value, $fonts[$size], $brushes[$tone], [single]$x, [single]$y, [Drawing.StringFormat]::GenericTypographic)
}

function Mark($x, $y, $label, $tone, $fill) {
    $measurement = $graphics.MeasureString($label, $fonts[16], [int]::MaxValue, [Drawing.StringFormat]::GenericTypographic)
    Tile $x $y ([int][Math]::Ceiling($measurement.Width) + 24) 28 $fill
    Text ($x + 12) ($y + 4) $label $tone 16
}

function Rule($y) {
    Tile $left $y 1212 1 LIGHT
}

function Title($name, $detail) {
    Text $left 165 $name INK 34
    Text $left 220 $detail MUTED 18
    Rule 261
}

function Pair($y, $label, $value, $tone = 'INK') {
    Text $left $y $label MUTED 18 360
    Text 372 $y $value $tone 20
}

function PromptBar($value, $keys) {
    Rule 685
    Tile $left 705 1212 46 PANEL
    Tile $left 705 4 46 TEAL
    Text 91 717 '›' TEAL 24
    Text 122 718 $value INK 20
    Text $left 768 $keys MUTED 16
}

function Frame($section) {
    $graphics.Clear($palette.FrameMIST)
    Tile 33 26 1294 774 FrameEDGE
    Tile 34 27 1292 772 PAPER
    Tile 34 27 1292 115 FrameNAV
    Tile 55 48 4 22 FrameMINT
    Text 68 45 'TERMINAL' FrameMINT 18
    Text 193 45 'airk workbench' PAPER 18
    Text 1020 45 'ILLUSTRATIVE SESSION' LIGHT 16
    Tile 56 79 1248 1 MUTED
    Text $left 99 'WORKBENCH / HARBOR LEDGER' PAPER 20
    Text 476 100 'Search   Chat   Sub-agents   Records   Help' LIGHT 18
    Mark 1176 95 $section FrameVIOLET FrameLILAC
}

$evidence = @(
    'Each ledger row keeps the settlement date of its source entry.'
    'Retries reuse the source date even when the export date changes.'
)
# Fictional native receipt number for the display. The real UI reads it from Core.
$attachmentBytes = 618

$screens = [ordered]@{
    '01-start.png' = @{
        Tab = 'CHAT'
        Draw = {
            Title 'Harbor Ledger' 'Developer workspace  /  No active turn'
            Pair 291 'Project' '~/work/harbor-ledger'
            Pair 339 'Indexed read scope' 'Exporter @ 72bc620  +  Contracts @ 806d3c1' BLUE
            Pair 387 'Coverage' '2 ready  ·  Export checks index unavailable' GOLD
            Pair 435 'Intended write folder' '~/work/harbor-ledger/exporter'
            Pair 483 'Client' 'Codex selected  ·  Ask before editing'
            Pair 531 'Allow sub-agents' 'Off  ·  Limit 4 when enabled'
            Tile $left 597 1212 53 Highlight
            Text 92 613 'Start with /search to find evidence or type a prompt to prepare a draft.' TEAL 20
            PromptBar 'Type a prompt or / for commands' 'Enter  Prepare draft    /help  Workbench Help    Ctrl+C  Stop active turn'
        }
    }
    '02-search.png' = @{
        Tab = 'SEARCH'
        Draw = {
            Title 'Find evidence' 'Query: settlement date on retry'
            Mark $left 282 'PARTIAL COVERAGE' GOLD SAND
            Text 291 286 '2 indexes searched  ·  Export checks unavailable' MUTED 18
            Tile $left 326 1212 134 Highlight
            Text 93 340 '›  Contracts   docs/settlement.md:44–45' BLUE 20
            Text 126 370 'Indexed revision 806d3c1  ·  Contract' MUTED 16
            Text 126 400 $evidence[0] INK 18
            Text 126 426 $evidence[1] INK 18
            Text 93 482 '   Exporter    src/settlement.rs:88–89' BLUE 20
            Text 126 514 'Indexed revision 72bc620  ·  Code' MUTED 16
            Text 126 543 'let date = entry.settlement_date;' INK 18
            Tile $left 596 1212 1 LIGHT
            Text $left 620 'Showing 2 results  ·  More results available' MUTED 18
            PromptBar '/search settlement date on retry' 'Up/Down  Select    Enter  Open indexed passage    A  Add to context    P  Pin'
        }
    }
    '03-outgoing-preview.png' = @{
        Tab = 'CHAT'
        Draw = {
            Title 'Review outgoing evidence' 'Draft 4  /  Confirm Send after reviewing the frozen packet'
            Pair 283 'Destination' 'Codex (OpenAI)  ·  codex  ·  Billing unknown' BLUE
            Pair 318 'Intended write folder' '~/work/harbor-ledger/exporter  ·  Ask before editing'
            Pair 353 'Prompt' 'Update the exporter so retries retain the source settlement date.'
            Pair 388 'History / skill' 'Fresh session  /  none'
            Mark $left 434 'INCLUDE CONTEXT: ON' TEAL MINT
            Text 318 438 "$attachmentBytes / 4,096 attachment bytes" MUTED 18
            Tile $left 475 1212 108 Highlight
            Text 93 487 'Pinned  ·  Contracts @ 806d3c1  ·  docs/settlement.md:44–45' BLUE 18
            Text 93 520 $evidence[0] INK 18
            Text 93 547 $evidence[1] INK 18
            Text $left 609 'Local only  ·  1 code excerpt removed from the draft' GRAY 18
            PromptBar '/send' 'Enter  Review Send confirmation    B  Exact bytes    E  Edit    R  Remove    Esc  Back'
        }
    }
    '04-permission.png' = @{
        Tab = 'CHAT'
        Draw = {
            Title 'Conversation' 'Turn 07  /  Codex  /  Ask before editing'
            Text $left 282 'You     Update the exporter so retries retain the source settlement date.' INK 20
            Text $left 323 'Codex   The contract preserves the original date. I found the retry branch.' BLUE 20
            Text $left 364 '        I will update that branch and then check the behavior…' BLUE 20
            Tile $left 418 1212 224 FrameSAND
            Tile $left 418 4 224 FrameAMBER
            Text 96 437 'NEEDS YOU  ·  Permission p07  ·  Codex parent' GOLD 20
            Text 96 483 'Action      Edit src/settlement.rs' INK 20
            Text 96 519 'Target      Exporter / src/settlement.rs  ·  In intended write folder' INK 18
            Text 96 561 '[A] Allow once     [D] Deny' GOLD 20
            Text 96 603 'Select an offered choice. Enter alone leaves the request pending.' MUTED 18
            PromptBar '/permission' 'A/D  Choose a response    /stop  Stop this turn    Esc  Back to transcript'
        }
    }
    '05-subagents.png' = @{
        Tab = 'SUB-AGENTS'
        Draw = {
            Title 'Sub-agents' 'Turn 08  /  Selected parent: Codex  /  Allow sub-agents: On'
            Mark $left 281 '3 OF 4 CHILD STARTS USED' TEAL MINT
            Text 371 285 'Children started by the parent  ·  Shared admitted read scope' MUTED 18
            Text 100 336 'CHILD' MUTED 16 305
            Text 316 336 'CLIENT' MUTED 16 500
            Text 510 336 'STATUS' MUTED 16 670
            Text 682 336 'ASSIGNMENT' MUTED 16
            $rows = @(
                @('contract', 'Claude Code', 'Done', 'Compare the contract clauses', 'TEAL', 'MINT'),
                @('coverage', 'Copilot', 'Working', 'Locate retry regression coverage', 'BLUE', 'ICE'),
                @('release-note', 'Codex', 'Needs you', 'Draft the release note wording', 'FrameAMBER', 'FrameSAND')
            )
            $y = 371
            foreach ($row in $rows) {
                if ($row[0] -eq 'release-note') { Tile $left ($y - 7) 1212 48 Highlight }
                Text 100 $y $row[0] INK 20 305
                Text 316 $y $row[1] BLUE 20 502
                Mark 510 ($y - 1) $row[2] $row[4] $row[5]
                Text 682 $y $row[3] INK 20
                $y += 57
            }
            Tile $left 557 1212 88 FrameSAND
            Text 94 575 'release-note  ·  Human answer required for permission p12' GOLD 18
            Text 94 604 'Open the request to review the exact action and offered choices.' INK 18
            PromptBar '/subagents' 'Up/Down  Select    Enter  Inspect child    S  Stop selected child    /stop  Stop turn'
        }
    }
    '06-records-and-trail.png' = @{
        Tab = 'RECORDS'
        Draw = {
            Title 'Decision: Keep the source settlement date' 'Saved by you  /  Harbor Ledger  /  D-17'
            Pair 285 'Status / retention' 'Accepted  ·  90 days' TEAL
            Pair 322 'Indexed citation' 'Contracts @ 806d3c1  ·  docs/settlement.md:44–45' BLUE
            Pair 359 'Decision' 'Retries keep the original settlement date.'
            Rule 412
            Text $left 435 'TRAIL  ·  TURN 07  ·  OUTLINE CAPTURE' MUTED 18
            $y = 482
            $events = @(
                @('09:22', 'Observed', 'Edit reported by the host for src/settlement.rs', 'TEAL', 'MINT'),
                @('09:24', 'Agent report', 'Retry test passed', 'BLUE', 'ICE'),
                @('09:24', 'Missing witness', 'Saved test output unavailable; verification open', 'GOLD', 'SAND')
            )
            foreach ($event in $events) {
                Text 77 $y $event[0] MUTED 18 215
                Mark 220 ($y - 2) $event[1] $event[3] $event[4]
                Text 427 $y $event[2] INK 18
                $y += 43
            }
            Text $left 634 'Conversation text unavailable under outline capture' GRAY 18
            PromptBar '/records' 'Enter  Open citation    T  Inspect trail    Esc  Back to records'
        }
    }
    '07-command-palette.png' = @{
        Tab = 'HELP'
        Draw = {
            Title 'Commands' 'Type to filter  /  Open Help for syntax, scope and availability'
            $items = @(
                @('/search', 'Find indexed passages across this project'),
                @('/preview', 'Inspect destination and exact outgoing evidence'),
                @('/send', 'Confirm and send the current draft'),
                @('/stop', 'Stop the current turn and its children'),
                @('/permission', 'Inspect and answer an offered action'),
                @('/subagents', 'Inspect children in the active turn'),
                @('/records', 'Browse saved work and trail'),
                @('/help', 'Open Workbench Help'),
                @('/feedback', 'Review a public issue before submitting')
            )
            $y = 281
            foreach ($item in $items) {
                if ($y -eq 281) { Tile $left ($y - 4) 1212 37 Highlight }
                Text 93 $y $item[0] TEAL 20 352
                Text 362 $y $item[1] INK 20
                $y += 39
            }
            Text $left 645 'Local scoring is available through Workbench Help and settings.' MUTED 18
            PromptBar '/' 'Up/Down  Select    Enter  Open command    Esc  Dismiss'
        }
    }
}

$brushes = @{}
foreach ($tone in $palette.Keys) {
    $brushes[$tone] = [Drawing.SolidBrush]::new($palette[$tone])
}
try {
    foreach ($filename in $screens.Keys) {
        $image = [Drawing.Bitmap]::new($width, $height)
        $graphics = [Drawing.Graphics]::FromImage($image)
        try {
            $graphics.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            Frame $screens[$filename].Tab
            & $screens[$filename].Draw
            if (-not $CheckOnly) {
                $image.Save((Join-Path $PSScriptRoot $filename), [Drawing.Imaging.ImageFormat]::Png)
            }
            Write-Output $filename
        } finally {
            $graphics.Dispose()
            $image.Dispose()
        }
    }
} finally {
    foreach ($brush in $brushes.Values) { $brush.Dispose() }
    foreach ($font in $fonts.Values) { $font.Dispose() }
}
