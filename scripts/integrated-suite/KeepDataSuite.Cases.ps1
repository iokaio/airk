# SPDX-License-Identifier: Apache-2.0
# Disposable fixture scenarios and before/after evidence for the keep-data runner.

function Read-Body($Value) {
    if ($Value.structuredContent) { return $Value.structuredContent }
    if ($Value.content) { return ($Value.content[0].text | ConvertFrom-Json -AsHashtable -Depth 100) }
    $Value
}

function Read-SingleIndex($Value, [string]$IndexId) {
    $body = Read-Body $Value
    if ($body.schema -ne 'airk.combined-read/1') { return $body }
    $members = @($body.members)
    Require ($members.Count -eq 1 -and !$members[0].is_error -and $members[0].index_id -eq $IndexId) 'The read did not return the requested catalog member.'
    Read-Body $members[0].result
}

function Read-Catalog([string]$Name, [string]$Cli) {
    $catalog = Invoke-Json "$Name-catalog" $Cli @('library', 'list', '--all')
    $pages = @($catalog.pages)
    Require ($catalog.status -eq 'catalog_list' -and $pages.Count -gt 0 -and
        $pages[0].page.namespace -and $null -ne $pages[0].page.revision -and !$pages[-1].page.continuation) 'The catalog response is incomplete.'
    foreach ($page in $pages) {
        Require ($page.status -eq 'catalog_page' -and $page.page.namespace -eq $pages[0].page.namespace -and
            $page.page.revision -eq $pages[0].page.revision) 'The catalog changed during traversal.'
    }
    $catalog
}

function Capture-Empty([string]$Name, [string]$Cli, [string]$Source, [string]$Query) {
    $catalog = Read-Catalog $Name $Cli
    Require (@($catalog.pages | ForEach-Object { $_.page.items }).Count -eq 0) 'Expected a fresh, empty catalog.'
    $search = Invoke-Logged "$Name-unindexed-search" $Cli @('search', $Query, '--mode', 'lexical', '--output', 'json') $Source
    Check-Refusal "$Name-unindexed-search" $search '(?i)scope|unindexed|not registered|no index'
    $snapshot = @{
        state = 'empty'; catalog = $catalog; catalog_revision = $catalog.pages[0].page.revision
        namespace = $catalog.pages[0].page.namespace; files = 0; generation = $null; indexed_vectors = 0
        search = @(@{ query = $Query; stdout = $search.stdout; stderr = $search.stderr; exit_code = $search.exitCode })
    }
    Write-Json $Name $snapshot
    $snapshot
}

function Capture-Index([string]$Name, [string]$Cli, [string]$Source, [string]$Index, [string[]]$Queries) {
    $catalog = Read-Catalog $Name $Cli
    $entries = @($catalog.pages | ForEach-Object { $_.page.items } | Where-Object {
        $_.kind -eq 'index' -and !$_.value.tombstone -and $_.value.name -eq $Index
    })
    Require ($entries.Count -eq 1 -and $entries[0].value.id -match '^idx_[a-f0-9]{32}$' -and
        ($entries[0].value.backing.root -replace '^\\\\\?\\', '').TrimEnd('\', '/') -ieq $Source.TrimEnd('\', '/')) "Catalog did not identify precisely the expected $Index source."
    $indexId = $entries[0].value.id
    $rawStatus = Invoke-Json "$Name-index" $Cli @('index', 'status', '--index', $indexId) $Source
    $status = Read-SingleIndex $rawStatus $indexId
    Assert-Ready $status
    $search = @(
        foreach ($query in $Queries) {
            $response = Invoke-Logged "$Name-search" $Cli @('search', $query, '--index', $indexId, '--mode', 'lexical',
                '--limit', '8', '--output', 'json') $Source
            $searchBody = Read-SingleIndex (Read-JsonResult $response) $indexId
            Require ($searchBody.hits -is [array] -and $searchBody.hits.Count -gt 0) "No published hits for '$query'."
            foreach ($hit in $searchBody.hits) {
                Require ($hit.citation.path -and $hit.citation.start_line -ge 1 -and $hit.citation.content_hash) "A hit for '$query' has no precise citation."
            }
            @{ query = $query; stdout = $response.stdout }
        }
    )
    $settings = Invoke-Json "$Name-settings" $Cli @('settings', 'show')
    $snapshot = @{
        state = 'ready'; catalog = $catalog; catalog_revision = $catalog.pages[0].page.revision
        namespace = $catalog.pages[0].page.namespace; index_id = $indexId; raw_status = $rawStatus
        files = $status.files; generation = $status.generation; indexed_vectors = $status.indexed_vectors
        publication = $status.publication; vector_selection_digest = $status.vector_selection_digest
        search = $search; settings = $settings
    }
    Write-Json $Name $snapshot
    $snapshot
}

function Assert-Ready($Status) {
    Require ($Status.index_state -eq 'available' -and $Status.discovery_readiness.state -eq 'ready' -and
        $Status.semantic_readiness.state -eq 'ready' -and $Status.files -gt 0 -and $Status.generation -gt 0 -and
        $null -ne $Status.indexed_vectors -and $Status.indexed_vectors -ge 0 -and $Status.publication) 'The index has no ready lexical and semantic publication with file, generation and vector counts.'
}

function Start-FixtureIndex([string]$Id, [string]$Cli, [string]$Source, [string]$Name, $Layout) {
    $words = @('library', 'setup', '--name', $Name, '--root', $Source, '--watch', 'off')
    $review = Invoke-Json "$Id-draft" $Cli $words
    $registration = $review.draft.request.registration
    Require ($registration -and ($registration.root -replace '^\\\\\?\\', '') -ieq $Source -and
        $review.draft.request.setup_watch -eq $false) 'The index draft did not declare the intended unwatched source.'
    $data = Get-AirkCheckedPath ($registration.data_root -replace '^\\\\\?\\', '') $Layout.data
    Assert-AirkOutputPathObservation $data $local $identity | Out-Null
    $applied = Invoke-Json "$Id-apply" $Cli ($words + '--apply')
    $outcome = if ($applied.status -eq 'catalog_index_setup') { $applied.outcome } else { $applied }
    $indexId = $outcome.receipt.index_id
    Require ($outcome.status -eq 'catalog_index_setup_applied' -and $indexId -match '^idx_[a-f0-9]{32}$' -and
        $outcome.receipt.request.name -eq $Name -and $outcome.receipt.stage -eq 'ready') 'Apply did not create the reviewed fixture index.'
    Wait-Until "Fixture index $indexId did not become ready." {
        $status = Read-SingleIndex (Invoke-Json "$Id-readiness" $Cli @('index', 'status', '--index', $indexId) $Source) $indexId
        Require ($status.discovery_readiness.state -ne 'failed' -and $status.semantic_readiness.state -notin 'failed','disabled','unavailable') 'Fixture indexing reported failure or unavailable vectors.'
        if ($status.discovery_readiness.state -eq 'ready' -and $status.semantic_readiness.state -eq 'ready') {
            Assert-Ready $status
            return $true
        }
        $false
    } $ReadySeconds
}

function Compare-Index([string]$Name, $Before, $After) {
    foreach ($key in 'namespace', 'catalog_revision', 'index_id', 'files', 'generation', 'indexed_vectors', 'vector_selection_digest') {
        Require ($Before[$key] -ceq $After[$key]) "$Name changed $key."
    }
    Require ($Before.search.Count -eq $After.search.Count) "$Name changed the search query count."
    Require ((ConvertTo-Json $Before.publication -Depth 30 -Compress) -ceq (ConvertTo-Json $After.publication -Depth 30 -Compress)) "$Name changed the publication."
    $records = @(
        foreach ($i in 0..($Before.search.Count - 1)) {
            Require ($Before.search[$i].query -ceq $After.search[$i].query) "$Name changed a search query."
            @($Before.search[$i].stdout, $After.search[$i].stdout)
        }
    )
    $baseline = Join-Path $receipt "$Name-controls.json"
    Write-Json "$Name-controls" @{ searches = $records; before_settings = $Before.settings; after_settings = $After.settings }
    Read-JsonResult (Invoke-Logged "$Name-compare" $python @('-B', (Join-Path $PSScriptRoot 'keep-data-evidence.py'), 'compare', $baseline)) | Out-Null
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
        Invoke-Json "$Name-start" $cli @('service', 'start') | Out-Null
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
    $script:activeFixture = @{ layout = $layout.Clone(); kind = $currentKind }
    $seed = Read-Installation "$id-seed" $layout $currentKind $CandidateVersion
    Reclaim-ArchivedFixture
    $cli = Get-CliPath $layout $currentKind
    $seedIntegration = Get-Integration $layout
    Write-Json "$id-seed-integration" $seedIntegration
    if ($currentKind -eq 'inno') {
        Require ($seedIntegration.path -and $seedIntegration.login.Count -eq 1) 'The fixture seed lacks its owned PATH entry or login registration.'
    } else {
        Require (!$seedIntegration.path -and $seedIntegration.login.Count -eq 0) 'Copy-only setup changed user PATH or login registration.'
    }
    $empty = Capture-Empty "$id-empty" $cli $source $query
    Start-FixtureIndex "$id-index" $cli $source $index $layout
    $scoring = Invoke-Json "$id-saved-settings" $cli @('scoring', 'off')
    Require ($scoring.search_enabled -eq $false) 'Fixture Search reranking did not persist as disabled.'
    $settingsPath = Join-Path $layout.state 'agent-settings.json'
    Assert-AirkCreatedOutput $settingsPath $local $ExpectedSid | Out-Null
    $baselineLabel = if ($Row.removal -eq 'fresh') { "$id-after" } else { "$id-before" }
    $baseline = Capture-Index $baselineLabel $cli $source $index @($query)
    Require ($baseline.files -eq 2) 'The fixture publication must include its two known files.'

    if ($Row.cliRefusal) {
        $refused = Invoke-Logged "$id-cli-refusal" $cli @('service', 'uninstall', '--output', 'json')
        Check-Refusal "$id-cli-refusal" $refused 'requires --yes.*confirm removal'
        Compare-Index "$id-cli-same" $baseline (Capture-Index "$id-after-cli-refusal" $cli $source $index @($query))
    }

    switch ($Row.removal) {
        'fresh' {
            $archiveDir = Join-Path $layout.state 'workbench-records'
            $null = Assert-AirkOutputPathObservation $archiveDir $root $identity
            if (!(Test-Path -LiteralPath $archiveDir)) { New-OwnedDirectory $archiveDir $root | Out-Null }
            $null = Assert-AirkOutputPathObservation (Join-Path $archiveDir 'imports.sqlite3') $root $identity
            $older = Invoke-Logged "$id-old-private-archives" $python @('-B',(Join-Path $PSScriptRoot 'private-archive.py'),
                '--empty-slot',$root,'--cli',$cli,'--state',$layout.state) $cwd -Seconds 75
            Require ($older.exitCode -eq 0) 'unsupported_archive_version_missing: inspect the older private archive controls.'
        }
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
            # database. The previously captured semantic publication stays the baseline.
            Invoke-Json "$id-stop" $cli @('service', 'stop') | Out-Null
            $dataBefore = @(Get-Census @($layout.data))
            $settingsHash = (Get-FileHash -LiteralPath $settingsPath -Algorithm SHA256).Hash
            Write-Json "$id-data-before" $dataBefore
            if ($currentKind -eq 'inno') { Remove-Inno "$id-keep" $layout @() -Gui:($Row.removal -eq 'gui') }
            else { Remove-Portable "$id-keep" $layout }
            Capture-Removed "$id-kept" $layout $currentKind "$id-before.json" -Keep
            Assert-KeptData $layout $dataBefore
            Assert-AirkCreatedOutput $settingsPath $local $ExpectedSid | Out-Null
            $observedHash = (Get-FileHash -LiteralPath $settingsPath -Algorithm SHA256).Hash
            Require ($observedHash -eq $settingsHash) 'Keep changed the saved settings file.'
            Write-Json "$id-kept-settings" @{ path = $settingsPath; before = $settingsHash; after = $observedHash }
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
        $unsupported = '(?is)unsupported (?:saved )?service registry format|(?:unsupported|unreadable|incompatible).{0,100}(?:registry|777077)|(?:registry|777077).{0,100}(?:unsupported|unreadable|incompatible)'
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
        $script:activeFixture = @{ layout = $layout.Clone(); kind = $currentKind }
        Read-Installation "$label-installation" $layout $next $CandidateVersion | Out-Null
        $cli = Get-CliPath $layout $next
        if ($fresh) {
            $new = Capture-Empty "$label-empty" $cli $source $query
            Require ($new.namespace -ne $empty.namespace) 'Fresh reinstall reused the purged catalog namespace.'
            Start-FixtureIndex "$label-index" $cli $source $index $layout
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
