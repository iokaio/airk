# SPDX-License-Identifier: Apache-2.0
# Disposable fixture scenarios and before/after evidence for the keep-data runner.

function Read-Catalog([string]$Name, [string]$Cli) {
    $catalog = Invoke-Public "$Name-catalog" $Cli @('folder', 'list')
    Require ($null -ne $catalog.catalog_revision -and $catalog.folders -is [array]) 'The folder list is incomplete.'
    $catalog
}

function Read-IndexRow([string]$Name, [string]$Cli, [string]$Source, [string]$IndexId) {
    $rows = @((Invoke-Public $Name $Cli @('index', 'status', '--in', $IndexId) $Source).folders)
    Require ($rows.Count -eq 1 -and $rows[0].index_id -ceq $IndexId) 'Index status did not name precisely the requested folder.'
    $rows[0]
}

function Capture-Empty([string]$Name, [string]$Cli, [string]$Source, [string]$Query) {
    $catalog = Read-Catalog $Name $Cli
    Require ($catalog.folders.Count -eq 0) 'Expected a fresh, empty catalog.'
    $refusal = Invoke-Public "$Name-unindexed-search" $Cli @('search', $Query) $Source -Refusal @{ code = 'scope_required'; exit = 1; retryable = $false }
    $snapshot = @{
        state = 'empty'; catalog = $catalog; catalog_revision = $catalog.catalog_revision
        files = 0; generation = $null; indexed_vectors = 0
        search = @(@{ query = $Query; refusal = $refusal })
    }
    Write-Json $Name $snapshot
    $snapshot
}

function Capture-Index([string]$Name, [string]$Cli, [string]$Source, [string]$Index, [string[]]$Queries) {
    $catalog = Read-Catalog $Name $Cli
    $entries = @($catalog.folders | ForEach-Object { $_.index } | Where-Object name -ceq $Index)
    Require ($entries.Count -eq 1 -and $entries[0].id -cmatch '^idx_[a-f0-9]{32}$' -and
        ($entries[0].backing.root -replace '^\\\\\?\\', '').TrimEnd('\', '/') -ieq $Source.TrimEnd('\', '/')) "Catalog did not identify precisely the expected $Index source."
    $indexId = $entries[0].id
    $row = Read-IndexRow "$Name-index" $Cli $Source $indexId
    $status = $row.index_status
    Assert-Ready $status
    Require ($row.watch.enabled -eq $false) 'The saved choice to leave this folder unwatched was lost.'
    $search = @(
        foreach ($query in $Queries) {
            $found = Invoke-Public "$Name-search" $Cli @('search', $query, '--in', $indexId, '--limit', '8') $Source
            Require ($found.results -is [array] -and $found.results.Count -gt 0) "No published results for '$query'."
            foreach ($hit in $found.results) {
                $cited = $hit.citation
                Require ($hit.at.index_id -ceq $indexId -and $hit.at.path -and $hit.content_hash -and
                    $cited.at.index_id -ceq $indexId -and $cited.at.path -ceq $hit.at.path -and
                    $cited.content_hash -ceq $hit.content_hash -and $cited.location.Count -eq 1) "A result for '$query' has no citation of its own place."
            }
            @{ query = $query; data = $found }
        }
    )
    $snapshot = @{
        state = 'ready'; catalog = $catalog; catalog_revision = $catalog.catalog_revision; index_id = $indexId; index_status = $status; watch = $row.watch.enabled
        files = $status.files; generation = $status.generation; indexed_vectors = $status.indexed_vectors
        publication = $status.publication; vector_selection_digest = $status.vector_selection_digest
        search = $search
    }
    Write-Json $Name $snapshot
    $snapshot
}

function Assert-Ready($Status) {
    Require ($Status.index_state -eq 'available' -and $Status.discovery_readiness.state -eq 'ready' -and
        $Status.files -gt 0 -and $Status.generation -gt 0 -and $Status.publication) 'The index has no ready discovery and lexical publication.'
}

function Start-FixtureIndex([string]$Id, [string]$Cli, [string]$Source, [string]$Name, $Layout) {
    $words = @('folder', 'add', $Source, '--name', $Name, '--watch', 'off')
    $review = Invoke-Public "$Id-draft" $Cli ($words + '--preview')
    $registration = $review.draft.request.registration
    Require ($registration -and ($registration.root -replace '^\\\\\?\\', '') -ieq $Source -and
        $review.draft.request.setup_watch -eq $false) 'The index draft did not declare the intended unwatched source.'
    $data = Get-AirkCheckedPath ($registration.data_root -replace '^\\\\\?\\', '') $Layout.data
    Assert-AirkOutputPathObservation $data $local $identity | Out-Null
    $applied = Invoke-Public "$Id-apply" $Cli ($words + @('--apply', $review.request_id))
    $indexId = $applied.receipt.index_id
    Require ($applied.request_id -ceq $review.request_id -and $applied.receipt.request_digest -ceq $review.request_digest -and
        $indexId -cmatch '^idx_[a-f0-9]{32}$' -and $applied.receipt.request.name -ceq $Name -and
        $applied.receipt.stage -eq 'ready') 'Apply did not create the reviewed fixture index.'
    Wait-Until "Fixture index $indexId did not become ready." {
        $status = (Read-IndexRow "$Id-readiness" $Cli $Source $indexId).index_status
        Require ($status.discovery_readiness.state -ne 'failed') 'Fixture indexing reported discovery failure.'
        if ($status.discovery_readiness.state -eq 'ready') {
            Assert-Ready $status
            return $true
        }
        $false
    } $ReadySeconds
    # The catalog's namespace, which a purge must not leave behind.
    $applied.receipt.request.key.namespace
}

function Compare-Index([string]$Name, $Before, $After) {
    foreach ($side in $Before, $After) {
        Assert-Ready $side.index_status
        Require (@($side.search).Count -gt 0 -and @($side.search | Where-Object { !@($_.data.results).Count }).Count -eq 0) "$Name has a search control without a result."
    }
    foreach ($key in 'catalog_revision', 'index_id', 'watch', 'files', 'generation', 'indexed_vectors', 'vector_selection_digest') {
        Require ($Before[$key] -ceq $After[$key]) "$Name changed $key."
    }
    Require ($Before.search.Count -eq $After.search.Count) "$Name changed the search query count."
    Require ((ConvertTo-Json $Before.publication -Depth 30 -Compress) -ceq (ConvertTo-Json $After.publication -Depth 30 -Compress)) "$Name changed the publication."
    # What the index holds and covers. Its progress and observation times may move.
    $held = foreach ($side in $Before, $After) {
        ConvertTo-Json -Depth 30 -Compress @('index_state','discovery_readiness' | ForEach-Object { $side.index_status[$_] })
    }
    Require ($held[0] -ceq $held[1]) "$Name changed the index status."
    $folders = foreach ($side in $Before, $After) { ConvertTo-Json $side.catalog -Depth 100 -Compress }
    Require ($folders[0] -ceq $folders[1]) "$Name changed the folder list."
    foreach ($i in 0..($Before.search.Count - 1)) {
        Require ($Before.search[$i].query -ceq $After.search[$i].query) "$Name changed a search query."
    }
    $controls = Join-Path $receipt "$Name-controls.json"
    Write-Json "$Name-controls" @{ before = @($Before.search); after = @($After.search) }
    Read-JsonResult (Invoke-Logged "$Name-compare" $python @('-B', (Join-Path $PSScriptRoot 'keep-data-evidence.py'), 'compare', $controls)) | Out-Null
}

function Capture-Removed([string]$Name, $Layout, [string]$Kind, $Baseline, [switch]$Keep) {
    Check-Removed $Layout $Kind -Keep:$Keep
    Write-Json $Name @{
        state = if ($Keep) { 'kept-offline' } else { 'purged' }
        catalog_revision = $null; files = $null; generation = $null; indexed_vectors = $null; search = $null
        reason = 'The verified service and its read surface have been removed.'
        before_snapshot = $Baseline; locations = $Layout
        data_census = if ($Keep) { @(Get-Census @($Layout.data)) }
        integration = Get-Integration $Layout
    }
}

function Check-Removed($Layout, [string]$Kind, [switch]$Keep) {
    Require ((Test-EmptySlot) -and ![IO.File]::Exists((Get-CliPath $Layout $Kind))) 'Removal left an active installation or program.'
    $integration = Get-Integration $Layout
    Require (!$integration.path -and $integration.login.Count -eq 0) 'Removal left a user PATH entry or login registration.'
    $program = @(Get-OwnedEntries $Layout.program | Where-Object { !$_.PSIsContainer -and $_.Extension -ieq '.exe' })
    Require ($program.Count -eq 0) 'Removal left executable program payload.'
    if ($Keep) {
        Require ([IO.Directory]::Exists($Layout.data) -and [IO.Directory]::Exists($Layout.state)) 'Keep removed data or state.'
    } else {
        foreach ($role in 'data', 'state', 'cache', 'logs') {
            $place = $Layout[$role]
            if (!(Test-Path -LiteralPath $place)) { continue }
            $entries = @(Get-ChildItem -LiteralPath $place -Force | Where-Object {
                !($role -eq 'state' -and $_.PSIsContainer -and $_.Name -eq 'setup')
            })
            Require ($entries.Count -eq 0) "Purge left payload in the $role root."
        }
    }
}

function Install-Portable([string]$Name, $Layout, [string]$Refusal) {
    if (!$Refusal) { Require (Test-EmptySlot) 'Portable setup requires an empty per-user slot.' }
    Approve-Layout $Layout
    Require (!(Test-Path -LiteralPath $Layout.program)) 'The portable extraction destination must be fresh.'
    $archivePath = Resolve-Artifact $PortableZip $PortableSha256
    $archive = [IO.Compression.ZipFile]::OpenRead($archivePath)
    try {
        Check-FreeSpace (($archive.Entries | Measure-Object -Property Length -Sum).Sum)
        New-OwnedDirectory $Layout.program $local
        foreach ($entry in $archive.Entries) {
            $file = Get-AirkCheckedPath (Join-Path $Layout.program $entry.FullName) $Layout.program
            if (!$entry.Name) { New-OwnedDirectory $file $local; continue }
            New-OwnedDirectory ([IO.Path]::GetDirectoryName($file)) $local
            Assert-AirkOutputPathObservation $file $local $identity | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $file)
            Assert-AirkCreatedOutput $file $local $ExpectedSid | Out-Null
        }
    } finally { $archive.Dispose() }
    $cli = Get-CliPath $Layout 'portable'
    Assert-InnoSignature $cli
    $words = @('service', 'setup', '--portable', '--program', $Layout.program, '--data', $Layout.data,
        '--state', $Layout.state, '--cache', $Layout.cache, '--logs', $Layout.logs, '--output', 'json')
    $script:actionUnsettled = $true
    $result = Invoke-Logged $Name $cli $words -Setup -Seconds 1800
    if ($Refusal) { Check-Refusal $Name $result $Refusal }
    else {
        Read-JsonResult $result | Out-Null
        Invoke-Public "$Name-start" $cli @('service', 'start') | Out-Null
    }
    Get-OwnedEntries $Layout.root | Out-Null
    $script:actionUnsettled = $false
}

function Remove-Portable([string]$Name, $Layout) {
    Get-AirkCheckedPath $Layout.root $scratch | Out-Null
    Approve-Layout $Layout
    $script:actionUnsettled = $true
    $cli = Get-CliPath $Layout 'portable'
    $result = Read-JsonResult (Invoke-Logged $Name $cli @('service', 'uninstall', '--yes', '--output', 'json') -Setup)
    Require ($result.started -eq $true -and $result.delete_indexes -eq 'keep' -and $result.operation_id -match '^[a-f0-9]{32}$') 'Portable uninstall did not start a keep-data operation.'
    $nativeReceipt = Get-AirkCheckedPath $result.receipt $Layout.state
    Require ($nativeReceipt -ieq (Join-Path $Layout.state "setup/$($result.operation_id).json")) 'Portable uninstall reported an unexpected receipt.'
    Wait-Until 'Native portable keep uninstall did not settle.' {
        if (![IO.File]::Exists($nativeReceipt)) { return $false }
        Assert-AirkCreatedOutput $nativeReceipt $local $ExpectedSid | Out-Null
        $native = Get-Content -LiteralPath $nativeReceipt -Raw | ConvertFrom-Json -AsHashtable
        Require (!$native.failure) "Native portable removal failed. See $nativeReceipt."
        if ($native.closed -and $native.operation_id -eq $result.operation_id -and (Test-EmptySlot) -and ![IO.File]::Exists($cli)) {
            Write-Json "$Name-native" $native
            return $true
        }
        $false
    } 180
    if ($result.operation) {
        $recovery = [IO.Path]::GetDirectoryName((Get-AirkCheckedPath $result.operation $processTemp))
        Get-OwnedEntries $recovery | Out-Null
    }
    $script:actionUnsettled = $false
}

function Add-Fixture([string]$Source) {
    New-OwnedDirectory $Source $checkout
    foreach ($item in @(
        @{ name = 'sundial.md'; text = "# Sundial calibration" + [Environment]::NewLine + 'The heliotropestone calibrates the fictional Meridian Observatory sundial.' }
        @{ name = 'gate.md'; text = "# Meridian gate" + [Environment]::NewLine + 'The fictional gate opens when the cedar counterweight reaches its mark.' }
    )) {
        $file = Join-Path $Source $item.name
        Assert-AirkOutputPathObservation $file $checkout $identity | Out-Null
        New-Item -ItemType File -Path $file -Value $item.text | Out-Null
        Assert-AirkCreatedOutput $file $checkout $ExpectedSid | Out-Null
    }
}

function Get-SourceHashes([string]$Source) {
    @(Get-ChildItem -LiteralPath $Source -File -Force -Recurse | Sort-Object FullName |
        ForEach-Object { Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256 })
}

function Reclaim-ArchivedFixture {
    $pending = $script:pendingCleanup
    if (!$pending) { return }
    if ($pending.operation) {
        $currentOwner = Read-SetupOwner
        Require ($currentOwner.operation.operation_id -ne $pending.operation) 'Native setup still needs the previous fixture roots.'
        $history = Join-Path $authority "setup-history/$($pending.operation).json"
        Assert-AirkCreatedOutput $history $local $ExpectedSid | Out-Null
    }
    $size = (Get-OwnedEntries $pending.root | Where-Object { !$_.PSIsContainer } | Measure-Object -Property Length -Sum).Sum
    Remove-OwnedTree $pending.root
    Write-Json "$($pending.id)-cleanup" @{ root = $pending.root; archived_operation = $pending.operation
        reclaimed_file_bytes = $size; local_free_bytes = Get-FreeBytes $local }
    $script:pendingCleanup = $null
}

function Invoke-Case($Row) {
    $id = $Row.id
    $root = Join-Path $scratch $id
    Require ((Test-EmptySlot) -and !(Test-Path -LiteralPath $root)) "$id requires a vacant slot and a fresh disposable root."
    $layout = New-Layout $root (Join-Path $root $(if ($Row.seed -eq 'inno') { 'program' } else { 'portable-seed' }))
    $source = Join-Path $receipt "sources/$id"
    Add-Fixture $source
    $hashes = Get-SourceHashes $source
    Write-Json "$id-source-before" $hashes
    $index = 'keep-data-fixture'
    $query = 'heliotropestone'
    $currentKind = $Row.seed
    if ($Row.removal -eq 'fresh') {
        Write-Json "$id-no-installation" @{ state = 'absent'; catalog_revision = $null; files = 0; generation = $null; indexed_vectors = 0; search = $null }
    }
    if ($currentKind -eq 'inno') { Install-Inno "$id-seed" $layout }
    else { Install-Portable "$id-seed" $layout }
    $seed = Read-Installation "$id-seed" $layout $currentKind $CandidateVersion
    $script:activeFixture = @{ layout = $layout.Clone(); kind = $currentKind }
    Reclaim-ArchivedFixture
    $cli = Get-CliPath $layout $currentKind
    $seedIntegration = Get-Integration $layout
    Write-Json "$id-seed-integration" $seedIntegration
    if ($currentKind -eq 'inno') {
        Require ($seedIntegration.path -and $seedIntegration.login.Count -eq 1) 'The fixture seed lacks its owned PATH entry or login registration.'
    } else {
        Require (!$seedIntegration.path -and $seedIntegration.login.Count -eq 0) 'Copy-only setup changed user PATH or login registration.'
    }
    Capture-Empty "$id-empty" $cli $source $query | Out-Null
    $seedNamespace = Start-FixtureIndex "$id-index" $cli $source $index $layout
    $baselineLabel = if ($Row.removal -eq 'fresh') { "$id-after" } else { "$id-before" }
    $baseline = Capture-Index $baselineLabel $cli $source $index @($query)
    Require ($baseline.files -eq 2) 'The fixture publication must include its two known files.'

    if ($Row.cliRefusal) {
        $refused = Invoke-Logged "$id-cli-refusal" $cli @('service', 'uninstall', '--output', 'json')
        Check-Refusal "$id-cli-refusal" $refused 'requires --yes.*confirm removal'
        Compare-Index "$id-cli-same" $baseline (Capture-Index "$id-after-cli-refusal" $cli $source $index @($query))
    }

    switch ($Row.removal) {
        'fresh' { }
        'live' {
            $other = New-Layout (Join-Path $root 'blocked-roots') (Join-Path $root 'blocked-portable')
            Install-Portable "$id-live-refused" $other -Refusal '(?is)uninstall.{0,120}(first|before|then)|(?:first|before).{0,120}uninstall'
            Require (!(Test-Path -LiteralPath $other.data) -and !(Test-Path -LiteralPath $other.state)) 'Refused copy-only setup created successor data or state.'
            $same = Read-Installation "$id-after-refusal" $layout 'inno' $CandidateVersion
            $liveIntegration = Get-Integration $layout
            Require ($same.installation.install_id -eq $seed.installation.install_id -and $liveIntegration.path -and
                $null -eq (Compare-Object $seedIntegration.login $liveIntegration.login)) 'The live installation or its integration changed.'
            Compare-Index "$id-same" $baseline (Capture-Index "$id-after" $cli $source $index @($query))
        }
        { $_ -in 'matrix','purge' } {
            $rows = if ($_ -eq 'matrix') { $matrix } else { @($matrix[-1]) }
            foreach ($item in $rows) {
                $label = "$id-$($item.id)"
                if ($item.removes) {
                    Remove-Inno $label $layout $item.flags
                    Capture-Removed "$label-after" $layout 'inno' "$id-before.json"
                    $script:activeFixture = $null
                    $currentKind = $null
                } else {
                    $dataPaths = @(Get-OwnedEntries $layout.data | ForEach-Object FullName | Sort-Object)
                    Remove-Inno $label $layout $item.flags -Refusal $item.refusal
                    $same = Read-Installation "$label-after" $layout 'inno' $CandidateVersion
                    $observedPaths = @(Get-OwnedEntries $layout.data | ForEach-Object FullName | Sort-Object)
                    $integration = Get-Integration $layout
                    Require ($same.installation.install_id -eq $seed.installation.install_id -and
                        $null -eq (Compare-Object $dataPaths $observedPaths) -and $integration.path -and $integration.login.Count -eq 1) 'An incomplete purge flag pair changed the installation, integration or data roster.'
                    Compare-Index "$label-same" $baseline (Capture-Index "$label-index" $cli $source $index @($query))
                    Require ($null -eq (Compare-Object $hashes (Get-SourceHashes $source) -Property Path, Hash)) 'A purge refusal changed fixture sources.'
                }
            }
        }
        default {
            # Stop to verify data bytes across removal without observing an open
            # database. The previously captured publication stays the baseline.
            Invoke-Public "$id-stop" $cli @('service', 'stop') | Out-Null
            $dataBefore = @(Get-Census @($layout.data))
            Write-Json "$id-data-before" $dataBefore
            if ($currentKind -eq 'inno') { Remove-Inno "$id-keep" $layout @() -Gui:($Row.removal -eq 'gui') }
            else { Remove-Portable "$id-keep" $layout }
            Capture-Removed "$id-kept" $layout $currentKind "$id-before.json" -Keep
            Assert-KeptData $layout $dataBefore
            $script:activeFixture = $null
            $currentKind = $null
        }
    }

    if ($Row.removal -eq 'format') {
        $db = Join-Path $layout.state 'service-1.4.sqlite3'
        foreach ($file in @($db, "$db-journal", "$db-wal", "$db-shm")) {
            Assert-AirkOutputPathObservation $file $local $identity | Out-Null
        }
        Read-JsonResult (Invoke-Logged "$id-format" $python @('-B', (Join-Path $PSScriptRoot 'keep-data-evidence.py'),
            'future-registry', $db)) | Out-Null
        Assert-AirkCreatedOutput $db $local $ExpectedSid | Out-Null
        Require (!(Test-Path -LiteralPath "$db-journal") -and !(Test-Path -LiteralPath "$db-wal") -and
            !(Test-Path -LiteralPath "$db-shm")) 'The format fixture has unsettled SQLite sidecars.'
        $beforeRefusal = @(Get-Census @($layout.data, $layout.state))
        # The registry's own typed refusal, with the schema number that the fixture wrote.
        $unsupported = '\bservice_registry_schema_unsupported\b[^\r\n]*\b777077\b'
        if ($Row.next -eq 'inno') { Install-Inno "$id-refused" $layout -Refusal $unsupported }
        else {
            $layout.program = Join-Path $root 'portable-next'
            Install-Portable "$id-refused" $layout -Refusal $unsupported
        }
        Require (Test-EmptySlot) 'Unreadable data acquired the installation slot.'
        $censusAfter = @(Get-Census @($layout.data, $layout.state))
        Write-Json "$id-format-before" $beforeRefusal
        Write-Json "$id-format-after" $censusAfter
        # A refusal can add a diagnostic or receipt. Each protected original
        # file must still exist with its original bytes.
        $afterByPath = @{}
        foreach ($entry in $censusAfter) { $afterByPath[$entry.path] = $entry.sha256 }
        foreach ($entry in $beforeRefusal) {
            Require ($afterByPath[$entry.path] -eq $entry.sha256) "Unreadable data changed: $($entry.path)"
        }
    } elseif ($Row.next -and $Row.removal -ne 'live') {
        $fresh = $Row.next -eq 'fresh-inno'
        $next = if ($Row.next -eq 'portable') { 'portable' } else { 'inno' }
        $layout.program = Join-Path $root $(if ($next -eq 'inno') { 'program' } else { 'portable-next' })
        $label = switch ($id) { '9.1' { '9.2' } '9.3' { '9.4' } default { "$id-adopt" } }
        if ($next -eq 'inno') { Install-Inno $label $layout -Gui:($Row.next -eq 'gui') }
        else { Install-Portable $label $layout }
        $currentKind = $next
        Read-Installation "$label-installation" $layout $next $CandidateVersion | Out-Null
        $script:activeFixture = @{ layout = $layout.Clone(); kind = $currentKind }
        $cli = Get-CliPath $layout $next
        if ($fresh) {
            Capture-Empty "$label-empty" $cli $source $query | Out-Null
            $namespace = Start-FixtureIndex "$label-index" $cli $source $index $layout
            Require ($namespace -and $seedNamespace -and $namespace -cne $seedNamespace) 'Fresh reinstall reused the purged catalog namespace.'
            $ready = Capture-Index "$label-after" $cli $source $index @($query)
            Require ($ready.files -eq 2) 'Fresh reinstall did not index both fixture source files.'
        } else {
            # The first read after verified health must be ready. No setup,
            # index request or readiness polling occurs on this path.
            Compare-Index "$label-same" $baseline (Capture-Index "$label-after" $cli $source $index @($query))
        }
    }

    $sourceAfter = Get-SourceHashes $source
    Write-Json "$id-source-after" $sourceAfter
    Require ($null -eq (Compare-Object $hashes $sourceAfter -Property Path, Hash)) 'Fixture source paths or bytes changed.'

    if ($currentKind -eq 'inno') {
        Remove-Inno "$id-cleanup" $layout $matrix[-1].flags
        Check-Removed $layout 'inno'
    } elseif ($currentKind -eq 'portable') {
        Remove-Portable "$id-cleanup" $layout
        Check-Removed $layout 'portable' -Keep
    }
    Require (Test-EmptySlot) 'The per-user slot must settle before disposing of fixture roots.'
    $script:activeFixture = $null
    $owner = Read-SetupOwner
    if ($owner) {
        Get-AirkCheckedPath ($owner.operation.locations.program -replace '^\\\\\?\\', '') $root | Out-Null
        Require ($owner.stage -eq 'settled') 'The previous fixture removal owner did not settle.'
    }
    # The next setup validates and archives the previous settled owner.
    # Its pinned directories and state receipts must survive that admission.
    $script:pendingCleanup = @{ id = $id; root = $root; operation = $owner.operation.operation_id }
}
