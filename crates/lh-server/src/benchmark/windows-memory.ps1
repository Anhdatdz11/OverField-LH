param([Parameter(Mandatory = $true)][int]$ServerPid)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class M0Memory {
    [StructLayout(LayoutKind.Sequential)]
    public struct Counters {
        public uint Size, Faults;
        public UIntPtr PeakWorkingSet, WorkingSet, QuotaPeakPaged, QuotaPaged,
            QuotaPeakNonpaged, QuotaNonpaged, Pagefile, PeakPagefile, PrivateUsage;
    }

    [DllImport("psapi.dll", SetLastError = true)]
    public static extern bool GetProcessMemoryInfo(IntPtr process, out Counters counters, uint size);
}
"@
$process = [System.Diagnostics.Process]::GetProcessById($ServerPid)
$size = [Runtime.InteropServices.Marshal]::SizeOf([type][M0Memory+Counters])
try {
    while ($null -ne [Console]::ReadLine()) {
        $record = New-Object M0Memory+Counters
        if (-not [M0Memory]::GetProcessMemoryInfo($process.Handle, [ref]$record, $size)) {
            throw [ComponentModel.Win32Exception]::new([Runtime.InteropServices.Marshal]::GetLastWin32Error())
        }
        [Console]::WriteLine(('{0} {1}' -f $record.WorkingSet.ToUInt64(), $record.PrivateUsage.ToUInt64()))
    }
}
finally {
    $process.Dispose()
}
