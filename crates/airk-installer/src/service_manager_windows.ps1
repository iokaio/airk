# SPDX-License-Identifier: Apache-2.0
# Fixed adapter code. The task identity is data; expected XML arrives on bounded stdin.
$ErrorActionPreference = 'Stop'
$airkInput = New-Object System.IO.StreamReader([Console]::OpenStandardInput(), [Text.Encoding]::UTF8)
$airkExpectedXml = $airkInput.ReadToEnd()
$airkScheduler = New-Object -ComObject 'Schedule.Service'
$airkScheduler.Connect()
$airkFolder = $airkScheduler.GetFolder('\')
function Resolve-AirkSid([String] $airkRaw) {
    if ([String]::IsNullOrEmpty($airkRaw)) { return '' }
    try {
        try {
            return (New-Object System.Security.Principal.SecurityIdentifier($airkRaw)).Value
        } catch {
            $airkAccount = New-Object System.Security.Principal.NTAccount($airkRaw)
            return ($airkAccount.Translate([System.Security.Principal.SecurityIdentifier])).Value
        }
    } catch {
        return ''
    }
}
function Get-AirkTaskIdentity([String] $airkXml) {
    $airkDoc = New-Object System.Xml.XmlDocument
    $airkDoc.PreserveWhitespace = $false
    $airkDoc.XmlResolver = $null
    $airkDoc.LoadXml($airkXml)
    $airkNs = New-Object System.Xml.XmlNamespaceManager($airkDoc.NameTable)
    $airkNs.AddNamespace('t', 'http://schemas.microsoft.com/windows/2004/02/mit/task')
    $airkPrincipals = New-Object System.Collections.ArrayList
    foreach ($airkP in @($airkDoc.SelectNodes('/t:Task/t:Principals/t:Principal', $airkNs))) {
        $airkUserNode = $airkP.SelectSingleNode('t:UserId', $airkNs)
        $airkUserText = if ($null -ne $airkUserNode) { [String] $airkUserNode.InnerText } else { '' }
        [void] $airkPrincipals.Add((Resolve-AirkSid $airkUserText))
    }
    $airkTriggers = New-Object System.Collections.ArrayList
    $airkOtherTriggers = 0
    foreach ($airkT in @($airkDoc.SelectNodes('/t:Task/t:Triggers/*', $airkNs))) {
        if ($airkT.LocalName -ceq 'LogonTrigger') {
            $airkUserNode = $airkT.SelectSingleNode('t:UserId', $airkNs)
            $airkUserText = if ($null -ne $airkUserNode) { [String] $airkUserNode.InnerText } else { '' }
            [void] $airkTriggers.Add((Resolve-AirkSid $airkUserText))
        } else {
            $airkOtherTriggers += 1
        }
    }
    return @{ principal_sids = @($airkPrincipals); trigger_sids = @($airkTriggers); other_triggers = $airkOtherTriggers }
}
if ($env:AIRK_SERVICE_SCAN -eq '1') {
    $airkEntries = New-Object System.Collections.ArrayList
    $airkSeen = 0
    foreach ($airkItem in @($airkFolder.GetTasks(1))) {
        $airkSeen += 1
        if ($airkSeen -gt 256) { break }
        if ($airkItem.Name -notmatch '^airk-service-[0-9a-f]{32}$') { continue }
        $airkExec = New-Object System.Collections.ArrayList
        $airkOther = 0
        foreach ($airkAction in @($airkItem.Definition.Actions)) {
            if ([int] $airkAction.Type -eq 0) {
                [void] $airkExec.Add(@{ path = [String] $airkAction.Path; arguments = [String] $airkAction.Arguments })
            } else {
                $airkOther += 1
            }
        }
        $airkIdentity = Get-AirkTaskIdentity $airkItem.Definition.XmlText
        [void] $airkEntries.Add(@{
            id = [String] $airkItem.Name
            exec = @($airkExec)
            other_actions = $airkOther
            principal_sids = $airkIdentity.principal_sids
            trigger_sids = $airkIdentity.trigger_sids
            other_triggers = $airkIdentity.other_triggers
        })
    }
    $airkScanBytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes((@{ entries = @($airkEntries) } | ConvertTo-Json -Compress -Depth 5))
    $airkScanOut = [Console]::OpenStandardOutput()
    $airkScanOut.Write($airkScanBytes, 0, $airkScanBytes.Length)
    $airkScanOut.Flush()
    exit 0
}
$airkTask = $null
try {
    $airkTask = $airkFolder.GetTask($env:AIRK_SERVICE_ID)
} catch {
    $airkFailure = $_.Exception
    while ($null -ne $airkFailure.InnerException) { $airkFailure = $airkFailure.InnerException }
    if ($airkFailure.HResult -ne -2147024894) { throw }
}
$airkResult = @{ loaded = $false; running = $false; definition_matches = $null }
if ($null -ne $airkTask) {
    $airkResult.loaded = $true
    $airkResult.running = switch ([int] $airkTask.State) {
        { $_ -eq 2 -or $_ -eq 4 } { $true }
        { $_ -eq 1 -or $_ -eq 3 } { $false }
        default { $null }
    }
    $airkResult.definition_matches = $false
    # Registered commands as data (Type 0 = exec), for orphaned-entry proof.
    # Task Scheduler bounds a task to 32 actions.
    $airkExec = New-Object System.Collections.ArrayList
    $airkOther = 0
    foreach ($airkAction in @($airkTask.Definition.Actions)) {
        if ([int] $airkAction.Type -eq 0) {
            [void] $airkExec.Add(@{ path = [String] $airkAction.Path; arguments = [String] $airkAction.Arguments })
        } else {
            $airkOther += 1
        }
    }
    $airkResult.exec = @($airkExec)
    $airkResult.other_actions = $airkOther
    $airkTaskIdentity = Get-AirkTaskIdentity $airkTask.Definition.XmlText
    $airkResult.principal_sids = $airkTaskIdentity.principal_sids
    $airkResult.trigger_sids = $airkTaskIdentity.trigger_sids
    $airkResult.other_triggers = $airkTaskIdentity.other_triggers
    if (-not [String]::IsNullOrEmpty($airkExpectedXml)) {
        # Ask the OS schema implementation to expand the same defaults on both
        # definitions. Registration-generated metadata does not identify execution.
        $airkExpectedTask = $airkScheduler.NewTask(0)
        $airkExpectedTask.XmlText = $airkExpectedXml
        function Convert-AirkDefinition([String] $airkXml) {
            $airkDocument = New-Object System.Xml.XmlDocument
            $airkDocument.PreserveWhitespace = $false
            $airkDocument.XmlResolver = $null
            $airkDocument.LoadXml($airkXml)
            $airkNamespaces = New-Object System.Xml.XmlNamespaceManager($airkDocument.NameTable)
            $airkNamespaces.AddNamespace('t', 'http://schemas.microsoft.com/windows/2004/02/mit/task')
            foreach ($airkName in @('URI', 'Date', 'Author', 'Version', 'Source')) {
                foreach ($airkNode in @($airkDocument.SelectNodes("/t:Task/t:RegistrationInfo/t:$airkName", $airkNamespaces))) {
                    [void] $airkNode.ParentNode.RemoveChild($airkNode)
                }
            }
            # Task Scheduler can export a logon trigger's SID as DOMAIN\name.
            # Compare native identities, while retaining empty/foreign principals
            # and every execution/trigger setting in the complete XML comparison.
            foreach ($airkNode in @($airkDocument.SelectNodes('/t:Task/t:Triggers/t:LogonTrigger/t:UserId | /t:Task/t:Principals/t:Principal/t:UserId', $airkNamespaces))) {
                if (-not [String]::IsNullOrEmpty($airkNode.InnerText)) {
                    try {
                        $airkIdentity = New-Object System.Security.Principal.SecurityIdentifier($airkNode.InnerText)
                    } catch {
                        $airkAccount = New-Object System.Security.Principal.NTAccount($airkNode.InnerText)
                        $airkIdentity = $airkAccount.Translate([System.Security.Principal.SecurityIdentifier])
                    }
                    $airkNode.InnerText = $airkIdentity.Value
                }
            }
            return $airkDocument.OuterXml
        }
        $airkResult.definition_matches = ((Convert-AirkDefinition $airkExpectedTask.XmlText) -ceq (Convert-AirkDefinition $airkTask.Definition.XmlText))
    }
}
$airkBytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes(($airkResult | ConvertTo-Json -Compress -Depth 4))
$airkOutput = [Console]::OpenStandardOutput()
$airkOutput.Write($airkBytes, 0, $airkBytes.Length)
$airkOutput.Flush()
