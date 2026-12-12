# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.4
# PowerShell 7.4+ on Windows: read the local JSON API from the native endpoint record.
# Plain HTTP on 127.0.0.1 with no token (U110); reads need a scope:
# -Index/-Set (arrays such as -Index a,b when run with &; one value each under
# pwsh -File) or -Workspace. -ControlDir is the service control directory that
# holds http-1/endpoint.json.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$ControlDir,
    [string]$Tool,
    [string]$Arguments = '{}',
    [string]$ArgumentsFile,
    [string[]]$Index,
    [string[]]$Set,
    [string]$Workspace
)
$ErrorActionPreference = 'Stop'
try {
    if (-not $IsWindows) { throw 'Use the Node/Python example on Unix; this protected-file reader requires Windows.' }
    Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;
public static class AirkLocalHttpExample {
    [StructLayout(LayoutKind.Sequential)] struct Information {
        public uint Attributes; public System.Runtime.InteropServices.ComTypes.FILETIME Creation, Access, Write;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }
    [DllImport("kernel32.dll", SetLastError=true)] static extern bool GetFileInformationByHandle(SafeFileHandle handle, out Information information);
    public static byte[] ReadPrivate(string path, int maximum) {
        using (var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read)) {
            Information before, after;
            if (!GetFileInformationByHandle(file.SafeFileHandle, out before) || before.Links != 1 || (before.Attributes & 0x410) != 0 || before.SizeHigh != 0 || before.SizeLow > maximum) throw new IOException("Unsafe protected file");
            byte[] bytes = new byte[maximum+1]; int used=0, read;
            while (used < bytes.Length && (read=file.Read(bytes,used,bytes.Length-used)) != 0) used+=read;
            if (!GetFileInformationByHandle(file.SafeFileHandle,out after) || before.Volume!=after.Volume || before.IndexHigh!=after.IndexHigh || before.IndexLow!=after.IndexLow || before.SizeHigh!=after.SizeHigh || before.SizeLow!=after.SizeLow || before.Write.dwHighDateTime!=after.Write.dwHighDateTime || before.Write.dwLowDateTime!=after.Write.dwLowDateTime || after.Links!=1 || used!=before.SizeLow) throw new IOException("Protected file changed");
            Array.Resize(ref bytes,used); return bytes;
        }
    }
    public sealed class Reply { public int Status; public string Body; }
    public static Reply Query(int port, string tool, string arguments) {
        // Plain HTTP straight to the literal loopback address: no proxy, no redirects.
        using(var handler=new HttpClientHandler { UseProxy=false, AllowAutoRedirect=false, AutomaticDecompression=DecompressionMethods.None, MaxResponseHeadersLength=64 }) {
            using(var client=new HttpClient(handler))
            using(var deadline=new CancellationTokenSource(125000)) {
                client.Timeout=Timeout.InfiniteTimeSpan;
                bool readTool=!String.IsNullOrEmpty(tool);
                string route="/api/v1/tools"+(readTool?"/"+tool:"");
                using(var request=new HttpRequestMessage(readTool?HttpMethod.Post:HttpMethod.Get,new Uri("http://127.0.0.1:"+port+route))) {
                    // U110: no Authorization header.
                    if(readTool) request.Content=new StringContent(arguments,Encoding.UTF8,"application/json");
                    using(var response=client.Send(request,HttpCompletionOption.ResponseHeadersRead,deadline.Token))
                    using(var stream=response.Content.ReadAsStream(deadline.Token))
                    using(var output=new MemoryStream()) {
                        byte[] buffer=new byte[16384]; int read;
                        while((read=stream.ReadAsync(buffer,0,buffer.Length,deadline.Token).GetAwaiter().GetResult())!=0) {
                            if(output.Length+read>1048576) throw new IOException("Response exceeds transport budget");
                            output.Write(buffer,0,read);
                        }
                        return new Reply { Status=(int)response.StatusCode, Body=new UTF8Encoding(false,true).GetString(output.ToArray()) };
                    }
                }
            }
        }
    }
}
'@
    function Read-NativePrivate([string]$Filename, [int]$Maximum) {
        if (-not [IO.Path]::IsPathFullyQualified($Filename)) { throw 'Expected absolute native reference' }
        $item = Get-Item -LiteralPath $Filename -Force
        if ($item -isnot [IO.FileInfo] -or $item.LinkType -or $item.Length -gt $Maximum) { throw 'Unsafe protected file' }
        $cursor = $item.Directory
        while ($null -ne $cursor) {
            if ($cursor.LinkTarget -or ($cursor.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Redirected protected reference' }
            $cursor = $cursor.Parent
        }
        $acl = Get-Acl -LiteralPath $Filename
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        try {
            $sid = $identity.User.Value
            $defaultOwner = $identity.Owner.Value
        } finally {
            $identity.Dispose()
        }
        $owner = $acl.GetOwner([Security.Principal.SecurityIdentifier]).Value
        if (!$owner -or ($owner -ne $sid -and $owner -ne $defaultOwner)) { throw 'Foreign protected file owner' }
        foreach ($rule in $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])) {
            if ($rule.AccessControlType -eq [Security.AccessControl.AccessControlType]::Allow -and $rule.IdentityReference.Value -notin @($sid, 'S-1-5-18', 'S-1-5-32-544')) { throw 'Foreign protected file access' }
        }
        $bytes = [AirkLocalHttpExample]::ReadPrivate($item.FullName, $Maximum)
        $after = Get-Item -LiteralPath $Filename -Force
        if ($after.LinkType -or $after.Length -ne $item.Length -or $after.LastWriteTimeUtc -ne $item.LastWriteTimeUtc) { throw 'Protected file changed' }
        return ,$bytes
    }
    if (-not [IO.Path]::IsPathFullyQualified($ControlDir)) { throw 'Expected the absolute service control directory' }
    $native = Join-Path $ControlDir 'http-1'
    $endpoint = [Text.Encoding]::UTF8.GetString((Read-NativePrivate (Join-Path $native 'endpoint.json') 65536)) | ConvertFrom-Json -AsHashtable -Depth 100
    if ($endpoint.schema -ne 1 -or $endpoint.state -cne 'ready') { throw 'The native endpoint is not ready; start the AIRK service' }
    if ($endpoint.url -cnotmatch '^http://127\.0\.0\.1:([1-9][0-9]{0,4})/mcp$') { throw 'Invalid loopback endpoint' }
    $port = [int]$Matches[1]
    if ($port -gt 65535) { throw 'Invalid loopback port' }
    $selectedTool = $null
    if ($ArgumentsFile) {
        if ($PSBoundParameters.ContainsKey('Arguments')) { throw 'Choose one argument input' }
        $Arguments = [Text.Encoding]::UTF8.GetString((Read-NativePrivate $ArgumentsFile 65536))
    }
    $scoped = $Index.Count -gt 0 -or $Set.Count -gt 0 -or $PSBoundParameters.ContainsKey('Workspace')
    if ($scoped -and -not $PSBoundParameters.ContainsKey('Tool')) { throw 'Scope options need -Tool' }
    if ($PSBoundParameters.ContainsKey('Tool')) {
        $parsed = $Arguments | ConvertFrom-Json -AsHashtable -Depth 100
        if ($Tool -cnotmatch '^[A-Za-z0-9_]{1,64}$' -or $parsed -isnot [Collections.IDictionary]) { throw 'Use an advertised tool and JSON argument object' }
        if ($scoped) {
            # U110: merge per-call scope selectors into the tool arguments.
            foreach ($pair in @(@('index_ids', $Index), @('index_set_ids', $Set))) {
                $values = @($pair[1] | Where-Object { $null -ne $_ })
                if ($values.Count -eq 0) { continue }
                # Assign directly: an if-expression would unroll a one-item list.
                $existing = @()
                if ($parsed.Contains($pair[0])) { $existing = $parsed[$pair[0]] }
                if ($existing -isnot [Array]) { throw ($pair[0] + ' must be a list') }
                $parsed[$pair[0]] = @($existing) + @($values | Where-Object { $existing -cnotcontains $_ })
            }
            if ($PSBoundParameters.ContainsKey('Workspace')) {
                if (-not [IO.Path]::IsPathFullyQualified($Workspace) -or ($parsed.Contains('workspace') -and $parsed['workspace'] -cne $Workspace)) { throw 'Use one absolute workspace folder' }
                $parsed['workspace'] = $Workspace
            }
            $Arguments = ConvertTo-Json -InputObject $parsed -Depth 100 -Compress
        }
        if ([Text.Encoding]::UTF8.GetByteCount($Arguments) -gt 65536) { throw 'Request exceeds transport budget' }
        $selectedTool = $Tool
    }
    $reply = [AirkLocalHttpExample]::Query($port, $selectedTool, $Arguments)
    $result = $reply.Body | ConvertFrom-Json -AsHashtable -Depth 100
    [Console]::Out.WriteLine($reply.Body) # Complete raw JSON, including refusals.
    if ($reply.Status -ne 200 -or $result.isError -eq $true) { exit 1 }
    exit 0
} catch {
    [Console]::Error.WriteLine('AIRK local HTTP read failed; check the service control directory and native status.')
    exit 1
}
