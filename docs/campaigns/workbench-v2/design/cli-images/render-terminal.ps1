# SPDX-License-Identifier: Apache-2.0
# Render the fictional Workbench console screens on a terminal cell grid.
[CmdletBinding()]
param([switch] $CheckOnly)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

[Flags()]
enum CellStyle {
    Normal = 0
    Bold = 1
    Dim = 2
    Underline = 4
}

class TerminalCell {
    [char] $Glyph
    [string] $Foreground
    [string] $Background
    [CellStyle] $Style

    TerminalCell([char] $glyph, [string] $foreground, [string] $background, [CellStyle] $style) {
        $this.Glyph = $glyph
        $this.Foreground = $foreground
        $this.Background = $background
        $this.Style = $style
    }
}

# Dark colors adapt the hues documented in README.md. Theme roles keep both
# presentations on the same screen definitions, including the cursor and chrome.
$themes = @{
    Dark = @{
        Canvas = '#111B25'; Panel = '#162633'; Header = '#18273A'; Footer = '#1D2D3D'
        Chrome = '#0C131C'; Tab = '#23364A'; Text = '#E5EEF5'; Muted = '#A0B3C2'; Rule = '#638093'
        Active = '#D6CFFF'; ActiveFill = '#382D63'; Green = '#98DEC1'; GreenFill = '#193D35'
        Blue = '#A4CFFF'; BlueFill = '#233A53'; Amber = '#FFD68C'; AmberFill = '#433219'
    }
    Light = @{
        Canvas = '#F2F4F8'; Panel = '#FFFFFF'; Header = '#E5EEF5'; Footer = '#E5EEF5'
        Chrome = '#D8DEE8'; Tab = '#F2F4F8'; Text = '#172C32'; Muted = '#465D63'; Rule = '#637D85'
        Active = '#5143B1'; ActiveFill = '#EFEDFF'; Green = '#006F60'; GreenFill = '#DDF2E8'
        Blue = '#315C83'; BlueFill = '#E5EEF5'; Amber = '#80541B'; AmberFill = '#FFF0CD'
    }
}

$rows = 36
$cellWidth = 12
$cellHeight = 24
$fontSize = 20
$project = 'Harbor Ledger'
$workspace = '~/work/harbor-ledger'
$writeFolder = "$workspace/exporter"
$promptText = 'Update the exporter so retries retain the source settlement date.'
$attachmentBytes = 618
$attachmentLimit = '4,096'
$readScope = 'Exporter @ 72bc620  +  Contracts @ 806d3c1'
$searchQuery = 'settlement date on retry'
$contractLocation = 'docs/settlement.md:44–45'
$evidence = @(
    'Each ledger row keeps the settlement date of its source entry.'
    'Retries reuse the source date even when the export date changes.'
)
$allowedGlyphs = '\A[ -~─│┌┐└┘├┤▌█›–…×↑↓⌄□·]+\z'

function New-TerminalGrid([int] $Columns, [int] $Rows, $Theme) {
    $cells = [TerminalCell[]]::new($Columns * $Rows)
    $empty = [TerminalCell]::new(' ', 'Text', 'Canvas', [CellStyle]::Normal)
    [Array]::Fill($cells, $empty)
    return @{ Columns = $Columns; Rows = $Rows; Cells = $cells; Theme = $Theme }
}

function Write-Cells(
    $Grid, [int] $X, [int] $Y, [string] $Text,
    [string] $Tone = 'Text', [string] $Fill, [CellStyle] $Style = 'Normal'
) {
    if ($Text.Length -eq 0) { return }
    if ($Text -cnotmatch $allowedGlyphs) { throw "Non-cell text at $X,$Y - $Text" }
    if ($X -lt 0 -or $Y -lt 0 -or $X + $Text.Length -gt $Grid.Columns -or $Y -ge $Grid.Rows) {
        throw "Text exceeds $($Grid.Columns)x$($Grid.Rows) at $X,$Y - $Text"
    }
    if (-not $Grid.Theme.ContainsKey($Tone) -or ($Fill -and -not $Grid.Theme.ContainsKey($Fill))) {
        throw "Unknown palette role at $X,$Y - $Tone / $Fill"
    }
    $offset = $Y * $Grid.Columns + $X
    for ($i = 0; $i -lt $Text.Length; $i++) {
        $index = $offset + $i
        $background = if ($Fill) { $Fill } else { $Grid.Cells[$index].Background }
        $Grid.Cells[$index] = [TerminalCell]::new($Text[$i], $Tone, $background, $Style)
    }
}

function Fill-Cells($Grid, [int] $X, [int] $Y, [int] $Width, [int] $Height, [string] $Fill) {
    if ($Width -lt 1 -or $Height -lt 1) { throw 'Cell rectangle needs a positive width and height' }
    $blank = ' ' * $Width
    for ($row = $Y; $row -lt $Y + $Height; $row++) {
        Write-Cells $Grid $X $row $blank -Fill $Fill
    }
}

function Write-Badge($Grid, [int] $X, [int] $Y, [string] $Label, [string] $Tone) {
    Write-Cells $Grid $X $Y "▌ $Label " $Tone ($Tone + 'Fill') Bold
}

function Write-Box(
    $Grid, [int] $X, [int] $Y, [int] $Width, [int] $Height, [string] $Label,
    [string] $Fill = 'Panel', [string] $Tone = 'Rule'
) {
    if ($Width -lt 4 -or $Height -lt 3 -or $Label.Length + 4 -gt $Width) {
        throw "Box or label exceeds allocated cells at $X,$Y - $Label"
    }
    Fill-Cells $Grid $X $Y $Width $Height $Fill
    $end = $X + $Width - 1
    $rule = '─' * ($Width - 2)
    Write-Cells $Grid $X $Y ("┌" + $rule + "┐") $Tone
    Write-Cells $Grid $X ($Y + $Height - 1) ("└" + $rule + "┘") $Tone
    for ($row = $Y + 1; $row -lt $Y + $Height - 1; $row++) {
        Write-Cells $Grid $X $row '│' $Tone
        Write-Cells $Grid $end $row '│' $Tone
    }
    Write-Cells $Grid ($X + 2) $Y " $Label " Text -Style Bold
}

function Write-BoxRule($Grid, [int] $X, [int] $Y, [int] $Width) {
    Write-Cells $Grid $X $Y ('├' + ('─' * ($Width - 2)) + '┤') Rule
}

function Write-Field(
    $Grid, [int] $X, [int] $Y, [int] $ValueX, [string] $Label, [string] $Value,
    [string] $Tone = 'Text'
) {
    if ($X + $Label.Length -ge $ValueX) { throw "Field label overlaps its value: $Label" }
    Write-Cells $Grid $X $Y $Label Muted
    Write-Cells $Grid $ValueX $Y $Value $Tone
}

function Write-Shell($Grid, [string] $View, [string] $Session) {
    $width = $Grid.Columns
    Fill-Cells $Grid 0 0 $width 2 Header
    Write-Cells $Grid 2 0 'AIRK WORKBENCH' Text -Style Bold
    Write-Cells $Grid 19 0 $project
    Write-Cells $Grid ($width - $Session.Length - 2) 0 $Session Muted
    $x = 2
    foreach ($tab in @('Search', 'Chat', 'Sub-agents', 'Records', 'Help')) {
        $label = " $tab "
        if ($tab -eq $View) {
            Write-Cells $Grid $x 1 $label Active ActiveFill Bold
        } else {
            Write-Cells $Grid $x 1 $label Muted
        }
        $x += $label.Length + 1
    }
    Write-Cells $Grid 0 2 ('─' * $width) Rule
}

function Write-Heading($Grid, [string] $Label, [string] $Note, [string] $Tone = 'Green') {
    Write-Cells $Grid 2 4 '▌' $Tone
    Write-Cells $Grid 4 4 $Label Text -Style Bold
    Write-Cells $Grid 4 5 $Note Muted
}

function Write-Composer($Grid, [string] $Draft, $Hints, [string] $Placeholder) {
    $width = $Grid.Columns
    Write-Cells $Grid 0 31 ('─' * $width) Rule
    Fill-Cells $Grid 2 32 ($width - 4) 1 Panel
    Write-Cells $Grid 2 32 '▌ ›' Green
    Write-Cells $Grid 6 32 $Draft
    $cursor = 6 + $Draft.Length
    Write-Cells $Grid $cursor 32 '█' Green
    if ($Placeholder) { Write-Cells $Grid ($cursor + 2) 32 $Placeholder -Style Dim }
    Fill-Cells $Grid 0 35 $width 1 Footer
    $x = 2
    foreach ($hint in $Hints) {
        $key = ' ' + $hint[0] + ' '
        Write-Cells $Grid $x 35 $key Active ActiveFill Bold
        Write-Cells $Grid ($x + $key.Length + 1) 35 $hint[1]
        $x += $key.Length + $hint[1].Length + 4
    }
}

function Write-StartScreen($Grid) {
    Write-Shell $Grid Chat 'No active turn'
    Write-Heading $Grid $project 'Developer workspace / No active turn'
    Write-Box $Grid 2 8 73 15 'Project and client'
    Write-Field $Grid 5 10 29 'Project' $workspace
    Write-Field $Grid 5 12 29 'Indexed read scope' $readScope Blue
    Write-Field $Grid 5 14 29 'Intended write folder' $writeFolder
    Write-BoxRule $Grid 2 16 73
    Write-Field $Grid 5 18 29 'Client' 'Codex selected · Ask before editing' Blue
    Write-Field $Grid 5 20 29 'Allow sub-agents' 'Off · Limit 4 when enabled'

    Write-Box $Grid 77 8 41 15 'Index coverage'
    Write-Badge $Grid 80 10 '2 ready' Green
    Write-Cells $Grid 80 12 'Exporter  @ 72bc620' Blue
    Write-Cells $Grid 80 13 'Contracts @ 806d3c1' Blue
    Write-BoxRule $Grid 77 15 41
    Write-Badge $Grid 80 17 'Unavailable' Amber
    Write-Cells $Grid 80 19 'Export checks index'
    Write-Cells $Grid 2 26 'Start with /search to find evidence or type a prompt to prepare a draft.' Green
    Write-Composer $Grid '' @(
        @('Enter', 'Prepare draft'), @('/help', 'Workbench Help'), @('Ctrl+C', 'Stop active turn')
    ) 'Type a prompt or / for commands'
}

function Write-SearchScope($Grid, [int] $X, [int] $Y, [int] $Width, [bool] $Narrow) {
    $height = if ($Narrow) { 5 } else { 13 }
    Write-Box $Grid $X $Y $Width $height 'Search scope'
    Write-Badge $Grid ($X + 3) ($Y + 2) 'PARTIAL COVERAGE' Amber
    $statsX = if ($Narrow) { $X + 24 } else { $X + 3 }
    $statsY = if ($Narrow) { $Y + 2 } else { $Y + 4 }
    Write-Cells $Grid $statsX $statsY '2 indexes searched'
    if ($Narrow) {
        Write-Cells $Grid ($X + 45) $statsY 'Export checks unavailable' Amber
    } else {
        Write-Cells $Grid ($X + 3) ($Y + 5) 'Export checks unavailable' Amber
    }
    $scopeY = if ($Narrow) { $Y + 3 } else { $Y + 8 }
    Write-Cells $Grid ($X + 3) $scopeY 'Contracts @ 806d3c1' Blue
    $exporterX = if ($Narrow) { $X + 27 } else { $X + 3 }
    $exporterY = if ($Narrow) { $scopeY } else { $scopeY + 1 }
    Write-Cells $Grid $exporterX $exporterY 'Exporter  @ 72bc620' Blue
}

function Write-SearchResults($Grid, [int] $X, [int] $Y, [int] $Width, [bool] $Narrow) {
    $height = if ($Narrow) { 9 } else { 19 }
    Write-Box $Grid $X $Y $Width $height 'Indexed passages'
    $left = $X + 3
    $selectedHeight = if ($Narrow) { 2 } else { 6 }
    Fill-Cells $Grid ($X + 1) ($Y + 2) ($Width - 2) $selectedHeight GreenFill
    Write-Cells $Grid ($X + 1) ($Y + 2) '▌' Green
    Write-Cells $Grid $left ($Y + 2) '› Contracts' Blue
    Write-Cells $Grid ($left + 14) ($Y + 2) $contractLocation Blue -Style Underline
    Write-Cells $Grid ($left + 2) ($Y + 3) 'Indexed revision 806d3c1 · Contract' Muted
    $other = $Y + 5
    if (-not $Narrow) {
        Write-Cells $Grid ($left + 2) ($Y + 5) $evidence[0]
        Write-Cells $Grid ($left + 2) ($Y + 6) $evidence[1]
        Write-BoxRule $Grid $X ($Y + 9) $Width
        $other = $Y + 11
    }
    Write-Cells $Grid ($left + 2) $other 'Exporter' Blue
    Write-Cells $Grid ($left + 14) $other 'src/settlement.rs:88–89' Blue -Style Underline
    Write-Cells $Grid ($left + 2) ($other + 1) 'Indexed revision 72bc620 · Code' Muted
    Write-Cells $Grid ($left + 2) ($other + 2) 'let date = entry.settlement_date;'
    if (-not $Narrow) {
        Write-BoxRule $Grid $X ($Y + 15) $Width
        Write-Cells $Grid $left ($Y + 17) 'Showing 2 results · More results available' Muted
    }
}

function Write-SearchScreen($Grid) {
    Write-Shell $Grid Search 'No active turn'
    Write-Heading $Grid 'Find evidence' "Query: $searchQuery"
    if ($Grid.Columns -eq 80) {
        Write-SearchScope $Grid 2 7 76 $true
        Write-SearchResults $Grid 2 13 76 $true
        Write-Box $Grid 2 23 76 5 'Selected passage · Contracts'
        Write-Cells $Grid 5 25 $evidence[0]
        Write-Cells $Grid 5 26 $evidence[1]
        Write-Cells $Grid 2 29 'Showing 2 results · More results available' Muted
    } else {
        Write-SearchResults $Grid 2 8 73 $false
        Write-SearchScope $Grid 77 8 41 $false
    }
    Write-Composer $Grid "/search $searchQuery" @(
        @('↑↓', 'Select'), @('Enter', 'Open indexed passage'), @('A', 'Add to context'), @('P', 'Pin')
    )
}

function Write-PreviewScreen($Grid) {
    Write-Shell $Grid Chat 'Draft 4'
    Write-Heading $Grid 'Review outgoing evidence' 'Draft 4 / Confirm Send after reviewing the frozen packet'
    Write-Box $Grid 2 8 79 10 'Outgoing draft'
    Write-Field $Grid 5 10 24 'Destination' 'Codex (OpenAI) · codex · Billing unknown' Blue
    Write-Field $Grid 5 12 24 'Write folder' "$writeFolder · Ask before editing"
    Write-Field $Grid 5 14 24 'History / skill' 'Fresh session / none'
    Write-Cells $Grid 5 16 'Prompt' Muted
    Write-Cells $Grid 14 16 $promptText

    Write-Box $Grid 2 20 79 9 'Attachment'
    Write-Badge $Grid 5 22 'Pinned' Green
    Write-Cells $Grid 17 22 'Contracts @ 806d3c1 ·' Blue
    Write-Cells $Grid 39 22 $contractLocation Blue -Style Underline
    Write-Cells $Grid 5 25 $evidence[0]
    Write-Cells $Grid 5 26 $evidence[1]

    Write-Box $Grid 83 8 35 21 'Context'
    Write-Badge $Grid 86 10 'INCLUDE CONTEXT: ON' Green
    Write-Cells $Grid 86 12 "$attachmentBytes / $attachmentLimit attachment bytes"
    Write-BoxRule $Grid 83 16 35
    Write-Cells $Grid 86 18 'Local only' Muted -Style Bold
    Write-Cells $Grid 86 20 '1 code excerpt removed from'
    Write-Cells $Grid 86 21 'the draft'
    Write-Composer $Grid '/send' @(
        @('Enter', 'Review Send confirmation'), @('B', 'Exact bytes'),
        @('E', 'Edit'), @('R', 'Remove'), @('Esc', 'Back')
    )
}

function Write-PermissionScreen($Grid) {
    Write-Shell $Grid Chat 'Turn 07 · Codex'
    Write-Heading $Grid 'Conversation' 'Turn 07 / Codex / Ask before editing'
    Write-Box $Grid 2 8 116 9 'Transcript'
    Write-Cells $Grid 5 10 'You' Text -Style Bold
    Write-Cells $Grid 15 10 $promptText
    Write-Cells $Grid 5 13 'Codex' Blue -Style Bold
    Write-Cells $Grid 15 13 'The contract preserves the original date. I found the retry branch.' Blue
    Write-Cells $Grid 15 14 'I will update that branch and then check the behavior…' Blue

    Write-Box $Grid 2 18 116 11 'Permission p07 · Codex parent' AmberFill Amber
    Write-Badge $Grid 5 20 'NEEDS YOU' Amber
    Write-Field $Grid 5 22 15 'Action' 'Edit src/settlement.rs'
    Write-Field $Grid 5 23 15 'Target' 'Exporter / src/settlement.rs · In intended write folder'
    Write-Cells $Grid 5 25 ' [A] Allow once ' Amber -Style Bold
    Write-Cells $Grid 24 25 ' [D] Deny ' Amber -Style Bold
    Write-Cells $Grid 5 27 'Select an offered choice. Enter alone leaves the request pending.'
    Write-Composer $Grid '/permission' @(
        @('A/D', 'Choose a response'), @('/stop', 'Stop this turn'), @('Esc', 'Back to transcript')
    )
}

function Write-SubagentsScreen($Grid) {
    Write-Shell $Grid 'Sub-agents' 'Turn 08 · Codex'
    Write-Heading $Grid 'Sub-agents' 'Turn 08 / Selected parent: Codex / Allow sub-agents: On'
    Write-Badge $Grid 2 7 '3 OF 4 CHILD STARTS USED' Green
    Write-Cells $Grid 31 7 'Children started by the parent · Shared admitted read scope' Muted
    Write-Box $Grid 2 9 116 11 'Children'
    Write-Cells $Grid 7 11 'CHILD' Muted
    Write-Cells $Grid 28 11 'CLIENT' Muted
    Write-Cells $Grid 48 11 'STATUS' Muted
    Write-Cells $Grid 68 11 'ASSIGNMENT' Muted
    Write-BoxRule $Grid 2 12 116
    $children = @(
        @('contract', 'Claude Code', 'Done', 'Compare the contract clauses', 'Green'),
        @('coverage', 'Copilot', 'Working', 'Locate retry regression coverage', 'Blue'),
        @('release-note', 'Codex', 'Needs you', 'Draft the release note wording', 'Amber')
    )
    $y = 13
    foreach ($child in $children) {
        if ($child[0] -eq 'release-note') {
            Fill-Cells $Grid 3 $y 114 1 GreenFill
            Write-Cells $Grid 4 $y '›' Green -Style Bold
        }
        Write-Cells $Grid 7 $y $child[0]
        Write-Cells $Grid 28 $y $child[1] Blue
        Write-Badge $Grid 48 $y $child[2] $child[4]
        Write-Cells $Grid 68 $y $child[3]
        $y += 2
    }
    Write-Box $Grid 2 22 116 6 'Selected child · release-note' AmberFill Amber
    Write-Cells $Grid 5 24 'Human answer required for permission p12' Amber -Style Bold
    Write-Cells $Grid 5 26 'Open the request to review the exact action and offered choices.'
    Write-Composer $Grid '/subagents' @(
        @('↑↓', 'Select'), @('Enter', 'Inspect child'), @('S', 'Stop selected child'), @('/stop', 'Stop turn')
    )
}

function Write-RecordsScreen($Grid) {
    Write-Shell $Grid Records 'Record D-17'
    Write-Heading $Grid 'Decision: Keep the source settlement date' 'Saved by you / Harbor Ledger / D-17'
    Write-Box $Grid 2 8 50 19 'Record'
    Write-Badge $Grid 5 10 'Accepted' Green
    Write-Cells $Grid 20 10 'Retention: 90 days' Muted
    Write-BoxRule $Grid 2 12 50
    Write-Cells $Grid 5 14 'Indexed citation' Muted
    Write-Cells $Grid 5 15 'Contracts @ 806d3c1' Blue
    Write-Cells $Grid 5 16 $contractLocation Blue -Style Underline
    Write-BoxRule $Grid 2 18 50
    Write-Cells $Grid 5 20 'Decision' Muted
    Write-Cells $Grid 5 22 'Retries keep the original settlement date.'

    Write-Box $Grid 54 8 64 19 'Trail · Turn 07 · Outline capture'
    $events = @(
        @('09:22', 'Observed', 'Edit reported by the host for src/settlement.rs', 'Green'),
        @('09:24', 'Agent report', 'Retry test passed', 'Blue'),
        @('09:24', 'Missing witness', 'Saved test output unavailable; verification open', 'Amber')
    )
    $y = 10
    foreach ($event in $events) {
        Write-Cells $Grid 57 $y $event[0] Muted
        Write-Badge $Grid 65 $y $event[1] $event[3]
        Write-Cells $Grid 65 ($y + 1) $event[2]
        $y += 4
    }
    Write-BoxRule $Grid 54 22 64
    Write-Cells $Grid 57 24 'Conversation text unavailable under outline capture' -Style Dim
    Write-Composer $Grid '/records' @(
        @('Enter', 'Open citation'), @('T', 'Inspect trail'), @('Esc', 'Back to records')
    )
}

function Write-PaletteScreen($Grid) {
    Write-Shell $Grid Help 'No active turn'
    Write-Box $Grid 19 5 82 24 'Commands'
    Write-Cells $Grid 22 7 'Type to filter / Open Help for syntax, scope and availability' Muted
    Write-BoxRule $Grid 19 9 82
    $commands = @(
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
    $y = 11
    foreach ($command in $commands) {
        if ($y -eq 11) {
            Fill-Cells $Grid 20 $y 80 1 GreenFill
            Write-Cells $Grid 21 $y '›' Green -Style Bold
        }
        Write-Cells $Grid 24 $y $command[0] Green
        Write-Cells $Grid 42 $y $command[1]
        $y++
    }
    Write-BoxRule $Grid 19 22 82
    Write-Cells $Grid 22 24 'Local scoring is available through Workbench Help and settings.' Muted
    Write-Composer $Grid '/' @(
        @('↑↓', 'Select'), @('Enter', 'Open command'), @('Esc', 'Dismiss')
    )
}

function New-WindowTab([int] $Columns, $Theme) {
    $tab = New-TerminalGrid $Columns 1 $Theme
    Fill-Cells $tab 0 0 $Columns 1 Chrome
    Write-Cells $tab 1 0 ' >_  airk workbench --console  × ' Text Tab
    Write-Cells $tab 34 0 '+  ⌄' Muted
    Write-Cells $tab ($Columns - 13) 0 '─    □    ×' Muted
    return $tab
}

function Paint-Grid($Grid, $Graphics, [int] $RowOffset, $Brushes, $Fonts, $Format) {
    $width = $Grid.Columns
    for ($row = 0; $row -lt $Grid.Rows; $row++) {
        $y = ($row + $RowOffset) * $cellHeight
        for ($column = 0; $column -lt $width; $column++) {
            $cell = $Grid.Cells[$row * $width + $column]
            $x = $column * $cellWidth
            $Graphics.FillRectangle($Brushes[$cell.Background], $x, $y, $cellWidth, $cellHeight)
            if ($cell.Glyph -eq ' ' -and -not $cell.Style.HasFlag([CellStyle]::Underline)) { continue }
            $tone = if ($cell.Style.HasFlag([CellStyle]::Dim)) { 'Muted' } else { $cell.Foreground }
            $font = if ($cell.Style.HasFlag([CellStyle]::Bold)) { $Fonts.Bold } else { $Fonts.Normal }
            $Graphics.SetClip([Drawing.Rectangle]::new($x, $y, $cellWidth, $cellHeight))
            try {
                $Graphics.DrawString([string] $cell.Glyph, $font, $Brushes[$tone], [single] $x, [single] $y, $Format)
                if ($cell.Style.HasFlag([CellStyle]::Underline)) {
                    $Graphics.FillRectangle($Brushes[$tone], $x, ($y + $cellHeight - 2), $cellWidth, 1)
                }
            } finally {
                $Graphics.ResetClip()
            }
        }
    }
}

$screens = @(
    @{ File = '01-start.png'; Draw = 'Write-StartScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '02-search.png'; Draw = 'Write-SearchScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '03-outgoing-preview.png'; Draw = 'Write-PreviewScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '04-permission.png'; Draw = 'Write-PermissionScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '05-subagents.png'; Draw = 'Write-SubagentsScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '06-records-and-trail.png'; Draw = 'Write-RecordsScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '07-command-palette.png'; Draw = 'Write-PaletteScreen'; Columns = 120; Theme = 'Dark' }
    @{ File = '03-outgoing-preview-light.png'; Draw = 'Write-PreviewScreen'; Columns = 120; Theme = 'Light' }
    @{ File = '02-search-80col.png'; Draw = 'Write-SearchScreen'; Columns = 80; Theme = 'Dark' }
)

$output = Join-Path $PSScriptRoot 'terminal'
if (-not $CheckOnly -and -not (Test-Path -LiteralPath $output -PathType Container)) {
    throw "Create the output directory before rendering: $output"
}

$format = [Drawing.StringFormat]::GenericTypographic
$fonts = @{}
try {
    $fonts.Normal = [Drawing.Font]::new('Cascadia Mono', $fontSize, [Drawing.FontStyle]::Regular, [Drawing.GraphicsUnit]::Pixel)
    $fonts.Bold = [Drawing.Font]::new('Cascadia Mono', $fontSize, [Drawing.FontStyle]::Bold, [Drawing.GraphicsUnit]::Pixel)
    if ($fonts.Normal.Name -ne 'Cascadia Mono' -or $fonts.Bold.Name -ne 'Cascadia Mono') {
        throw 'Install Cascadia Mono before rendering'
    }
    foreach ($screen in $screens) {
        $theme = $themes[$screen.Theme]
        $grid = New-TerminalGrid $screen.Columns $rows $theme
        & $screen.Draw $grid
        $tab = New-WindowTab $screen.Columns $theme
        $image = [Drawing.Bitmap]::new($screen.Columns * $cellWidth, ($rows + $tab.Rows) * $cellHeight)
        $graphics = [Drawing.Graphics]::FromImage($image)
        $brushes = @{}
        try {
            foreach ($role in $theme.Keys) {
                $brushes[$role] = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($theme[$role]))
            }
            $graphics.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            Paint-Grid $tab $graphics 0 $brushes $fonts $format
            Paint-Grid $grid $graphics $tab.Rows $brushes $fonts $format
            if (-not $CheckOnly) {
                $image.Save((Join-Path $output $screen.File), [Drawing.Imaging.ImageFormat]::Png)
            }
            Write-Output "$($screen.File) $($grid.Columns)x$($grid.Rows) cells $($image.Width)x$($image.Height) px"
        } finally {
            foreach ($brush in $brushes.Values) { $brush.Dispose() }
            $graphics.Dispose()
            $image.Dispose()
        }
    }
} finally {
    foreach ($font in $fonts.Values) { $font.Dispose() }
    $format.Dispose()
}
