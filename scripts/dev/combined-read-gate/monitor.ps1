# SPDX-License-Identifier: Apache-2.0
# Sample the physical volumes during a native gate. Runtime fixtures can
# deliberately deny directory listing while a test exercises source recovery.
function Get-AirkNativeGateDiskSample {
    param(
        [Parameter(Mandatory)][long]$AdmissionFreeC,
        [Parameter(Mandatory)][long]$ReservedC,
        [Parameter(Mandatory)][long]$FloorC,
        [Parameter(Mandatory)][long]$FloorD
    )
    $freeC = ([IO.DriveInfo]::new('C:\')).AvailableFreeSpace
    $freeD = ([IO.DriveInfo]::new('D:\')).AvailableFreeSpace
    $consumedC = [Math]::Max([long]0, $AdmissionFreeC - $freeC)
    $stopReason = if ($freeC -lt $FloorC + 2GB) {
        'C: free space reached the floor margin'
    } elseif ($freeD -lt $FloorD) {
        'D: free space fell below the floor'
    } elseif ($consumedC -gt $ReservedC - 1GB) {
        'C: observed growth reached the reservation margin'
    }
    [pscustomobject]@{
        utc = [DateTimeOffset]::UtcNow.ToString('o')
        c = $freeC
        d = $freeD
        observed_volume_growth_bytes = $consumedC
        stop_reason = $stopReason
    }
}
