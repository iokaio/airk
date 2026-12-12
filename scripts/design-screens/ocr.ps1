# SPDX-License-Identifier: Apache-2.0
# Offline OCR using the English Windows language pack and Windows PowerShell 5.1.
param(
    [Parameter(Mandatory)][string]$Queue,
    [Parameter(Mandatory)][string]$Output,
    [int]$Shard = 0,
    [int]$Shards = 1,
    [int]$Limit = 0
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Storage.Streams.IRandomAccessStream, Windows.Storage.Streams, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
$null = [Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime]
$method = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Length -eq 1 -and
    $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
} | Select-Object -First 1
function Complete($operation, [Type]$resultType) {
    $task = $method.MakeGenericMethod($resultType).Invoke($null, @($operation))
    $task.Wait()
    $task.Result
}
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
if (!$engine) { throw 'The Windows English OCR language pack is required.' }
$images = Get-Content -Raw -Encoding UTF8 -LiteralPath $Queue | ConvertFrom-Json
if ($Shard -lt 0 -or $Shards -le $Shard) { throw 'Invalid shard number' }
# CreateNew prevents replacement of a previous run or concurrent receipt.
$stream = [IO.File]::Open($Output, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::Read)
$writer = [IO.StreamWriter]::new($stream, [Text.UTF8Encoding]::new($false))
try {
    $done = 0
    for ($i = $Shard; $i -lt $images.Count; $i += $Shards) {
        if ($Limit -gt 0 -and $done -ge $Limit) { break }
        $row = $images[$i]
        $file = Complete ([Windows.Storage.StorageFile]::GetFileFromPathAsync($row.path)) ([Windows.Storage.StorageFile])
        $inputStream = Complete ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
        try {
            $decoder = Complete ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($inputStream)) ([Windows.Graphics.Imaging.BitmapDecoder])
            $lines = [Collections.Generic.List[object]]::new()
            $width = $decoder.PixelWidth
            $height = $decoder.PixelHeight
            # Two sizes help with the small text in editor tabs, dialogs and diagnostics.
            foreach ($scale in @(1, 2)) {
                if ([Math]::Max($width, $height) * $scale -gt [Windows.Media.Ocr.OcrEngine]::MaxImageDimension) { throw 'OCR input exceeds the supported dimensions' }
                $transform = [Windows.Graphics.Imaging.BitmapTransform, Windows.Graphics.Imaging, ContentType=WindowsRuntime]::new()
                $transform.ScaledWidth = $width * $scale
                $transform.ScaledHeight = $height * $scale
                $bitmap = Complete ($decoder.GetSoftwareBitmapAsync(
                    [Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8,
                    [Windows.Graphics.Imaging.BitmapAlphaMode]::Ignore, $transform,
                    [Windows.Graphics.Imaging.ExifOrientationMode]::IgnoreExifOrientation,
                    [Windows.Graphics.Imaging.ColorManagementMode]::DoNotColorManage
                )) ([Windows.Graphics.Imaging.SoftwareBitmap, Windows.Graphics.Imaging, ContentType=WindowsRuntime])
                try {
                    $result = Complete ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult, Windows.Foundation, ContentType=WindowsRuntime])
                    foreach ($line in $result.Lines) {
                        $left = $width; $top = $height; $right = 0; $bottom = 0
                        foreach ($word in $line.Words) {
                            $box = $word.BoundingRect
                            $left = [Math]::Min($left, [Math]::Floor($box.X / $scale))
                            $top = [Math]::Min($top, [Math]::Floor($box.Y / $scale))
                            $right = [Math]::Max($right, [Math]::Ceiling(($box.X + $box.Width) / $scale))
                            $bottom = [Math]::Max($bottom, [Math]::Ceiling(($box.Y + $box.Height) / $scale))
                        }
                        $lines.Add(@($left,$top,$right,$bottom,$line.Text))
                    }
                } finally { $bitmap.Dispose() }
            }
            $hasher = [Security.Cryptography.SHA256]::Create()
            $bytes = [IO.File]::OpenRead($row.path)
            try { $hash = [BitConverter]::ToString($hasher.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant() }
            finally { $bytes.Dispose(); $hasher.Dispose() }
            $record = @{ key=$row.key; sha256=$hash; width=$width; height=$height; lines=$lines.ToArray() }
            $writer.WriteLine((ConvertTo-Json -Depth 5 -Compress -InputObject $record))
            $writer.Flush()
            $done++
        } finally { $inputStream.Dispose() }
    }
} finally { $writer.Dispose() }
