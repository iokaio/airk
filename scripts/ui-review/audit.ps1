# SPDX-License-Identifier: Apache-2.0
# Windows PowerShell 5.1 provides the Windows.Media.Ocr runtime used here.
[CmdletBinding(DefaultParameterSetName = 'Batch')]
param(
    [Parameter(Mandatory = $true, ParameterSetName = 'Batch')][string]$CaptureDirectory,
    [Parameter(ParameterSetName = 'Batch')][switch]$Boards,
    [Parameter(ParameterSetName = 'Batch')][switch]$AdminDestinations,
    [Parameter(ParameterSetName = 'Batch')][switch]$Scoring,
    [Parameter(ParameterSetName = 'Batch')][switch]$ConsoleBoards,
    [Parameter(Mandatory = $true, ParameterSetName = 'Management')][string[]]$ManagementGallery
)
$ErrorActionPreference = 'Stop'
if ($ManagementGallery) {
    $variants = @('dark_panel', 'light_panel', 'dark_browser', 'light_browser', 'dark_narrow', 'light_narrow')
    $images = @(foreach ($manifest in $ManagementGallery) {
        foreach ($row in (Import-Csv -LiteralPath $manifest)) {
            foreach ($variant in $variants) {
                if (!$row.$variant) { continue }
                $image = Get-Item -LiteralPath $row.$variant
                if ($image.PSIsContainer -or $image.Extension -ne '.png') { throw 'Expected a Management PNG' }
                [PSCustomObject]@{ Name = "$($row.Number) $variant"; FullName = $image.FullName }
            }
        }
    })
    if (!$images.Count) { throw 'The Management gallery does not name any captures' }
    $frames = @()
} else {
    $batch = (Resolve-Path -LiteralPath $CaptureDirectory).Path
    $images = @(Get-ChildItem -LiteralPath $batch -File -Filter '*.png')
    $frames = @(Get-ChildItem -LiteralPath $batch -File -Filter 'console-*.txt')
}
if ($ManagementGallery) {
    # Gallery mode checks named screenshots and permits fictional paths.
} elseif ($ConsoleBoards) {
    $frames = @(Get-ChildItem -LiteralPath $batch -File -Filter '*-console-*.txt')
    $names = @($images.BaseName | Sort-Object)
    if (!$names.Count -or (Compare-Object $names @($frames.BaseName | Sort-Object)) -or
        ($names | Where-Object { $_ -notmatch '^(?:terminal-)?(?:0[1-9]|1[0-4])-[a-z0-9-]+-console-(?:80|120)$' })) {
        throw 'Expected a text frame and rendered image for each console observation'
    }
} elseif ($Scoring) {
    if ($Boards -or $AdminDestinations -or $frames.Count -or $images.Count -ne 3 -or
        (Compare-Object ($images.Name | Sort-Object) @('admin-local-scoring.png', 'project-local-scoring.png', 'project-passage-scoring.png'))) {
        throw 'Expected the Admin and project Local scoring captures and project passage results'
    }
} elseif ($AdminDestinations) {
    if ($Boards -or $frames.Count -or $images.Count -ne 4 -or
        (Compare-Object ($images.Name | Sort-Object) @('admin-help.png', 'admin-index-library.png', 'admin-local-scoring.png', 'admin-records.png'))) {
        throw 'Expected the four public Admin destination captures'
    }
} elseif ($Boards) {
    if (!$images.Count -or $frames.Count -or ($images | Where-Object { $_.Name -notmatch '^(0[1-9]|1[0-4])-[a-z0-9-]+-(web|vscode)\.png$' })) {
        throw 'Expected only named public Workbench board captures'
    }
} elseif ($images.Count -ne 8 -or $frames.Count -ne 20) { throw 'Expected eight images and twenty console frames' }

Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null = [Windows.Storage.Streams.IRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.SoftwareBitmap,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrResult,Windows.Foundation,ContentType=WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.IsGenericMethodDefinition -and $_.GetGenericArguments().Count -eq 1 -and
    $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq ('IAsyncOperation' + [char]96 + '1')
} | Select-Object -First 1
function Read-Operation($Operation, [type]$ResultType) {
    $task = $asTask.MakeGenericMethod($ResultType).Invoke($null, @($Operation))
    return $task.GetAwaiter().GetResult()
}
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
if (!$engine) { throw 'Windows OCR language unavailable' }
$account = [Security.Principal.WindowsIdentity]::GetCurrent().Name.Split('\')[-1]
$patterns = [ordered]@{
    account = [regex]::Escape($account)
    host = '\b' + [regex]::Escape([Environment]::MachineName) + '\b|\blocalhost\b|\b[\w-]+\.(?:local|lan|internal)\b'
    path = '(?i)(?<![a-z])[a-z]\s*:\s*[\\/]|\\\\[?.\w-]+\\|/(?:Users|home|private|var|tmp|mnt)/'
    email = '\b[\w.%+-]+@[\w.-]+\.[a-z]{2,}\b'
    secret = '(?i)\bbearer\s+[a-z0-9._~+/-]{8,}|[?#&](?:token|entry|access_token|grant)=[^&\s]+|\b(?:gh[pousr]_|github_pat_|sk-(?:proj-)?)[a-z0-9_-]{12,}'
}
function Test-Display([string]$Name, [string]$Text) {
    if ([string]::IsNullOrWhiteSpace($Text)) { throw "No visible text recovered from $Name" }
    foreach ($rule in $patterns.GetEnumerator()) {
        if ($Text -match $rule.Value) { throw "Public capture failed $($rule.Key) check in $Name" }
    }
}
$privateAtoms = @($account, [Environment]::MachineName, 'managementreview',
    'wbuimgmt', 'workspacesairk', 'airkverifymanagement', 'airkprivatefixture') |
    ForEach-Object { ($_ -replace '[^a-zA-Z0-9]', '').ToLowerInvariant() } | Where-Object Length -ge 4
$review = 0
foreach ($image in $images) {
    $file = Read-Operation ([Windows.Storage.StorageFile]::GetFileFromPathAsync($image.FullName)) ([Windows.Storage.StorageFile])
    $stream = Read-Operation ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
    try {
        $decoder = Read-Operation ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
        $bitmap = Read-Operation ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
        try {
            $ocr = Read-Operation ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
            if ($ManagementGallery) {
                $compact = ($ocr.Text -replace '[^a-zA-Z0-9]', '').ToLowerInvariant()
                $findings = @($privateAtoms | Where-Object { $compact.Contains($_) })
                if ([string]::IsNullOrWhiteSpace($ocr.Text) -or $findings.Count -or $ocr.Text -match '(?i)\bAppData\b|\bProgram\s+Files\b') {
                    $review++
                    Write-Output "REVIEW $($image.Name)"
                } else {
                    Write-Output "PASS $($image.Name)"
                }
                continue
            }
            Test-Display $image.Name $ocr.Text
            $display = Join-Path (Join-Path $batch 'raw') ($image.BaseName + '-public-display.txt')
            if ($ConsoleBoards) { $display = Join-Path $batch ($image.BaseName + '.txt') }
            Test-Display $image.Name ([IO.File]::ReadAllText($display))
            Write-Output "$($image.Name) checked by OCR and rendered text"
        } finally { $bitmap.Dispose() }
    } finally { $stream.Dispose() }
}
if ($ManagementGallery) {
    Write-Output "Checked $($images.Count) Management images. Flagged $review for visual inspection."
    return
}
foreach ($frame in $frames) {
    Test-Display $frame.Name ([IO.File]::ReadAllText($frame.FullName))
    Write-Output "$($frame.Name) checked from visible cells"
}
