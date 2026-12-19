param([int]$Seconds = 60)
$ErrorActionPreference = "Stop"
if ($Seconds -lt 5) { throw "Specify 5 seconds or more." }
$exe = (Resolve-Path "$PSScriptRoot\dist\CrabDock.exe").Path
$instances = @(Get-Process -Name CrabDock -ErrorAction SilentlyContinue | Where-Object Path -eq $exe)
if (!$instances.Count) { throw 'Launch dist\CrabDock.exe first.' }
$initial = ($instances | Measure-Object CPU -Sum).Sum
$timer = [System.Diagnostics.Stopwatch]::StartNew()
$samples = for ($sample = 1; $sample -le $Seconds; ++$sample) {
    Start-Sleep -Seconds 1
    foreach ($p in $instances) {
        $p.Refresh()
        if ($p.HasExited) { throw 'Process exited during measurement.' }
    }
    [pscustomobject]@{
        WorkingSetMiB = ($instances | Measure-Object WorkingSet64 -Sum).Sum / 1MB
        PrivateMiB = ($instances | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
        CpuSeconds = ($instances | Measure-Object CPU -Sum).Sum
    }
}
$elapsed = $timer.Elapsed.TotalSeconds
$core = 100 * ($samples[-1].CpuSeconds - $initial) / $elapsed
$ws = $samples | Measure-Object WorkingSetMiB -Average -Maximum
[pscustomobject]@{
    Processes = $instances.Count
    LogicalProcessors = [Environment]::ProcessorCount
    WallSeconds = [Math]::Round($elapsed, 2)
    MeanWorkingSetMiB = [Math]::Round($ws.Average, 2)
    PeakWorkingSetMiB = [Math]::Round($ws.Maximum, 2)
    MeanPrivateMiB = [Math]::Round(($samples | Measure-Object PrivateMiB -Average).Average, 2)
    OneCorePercent = [Math]::Round($core, 3)
    SystemPercent = [Math]::Round($core / [Environment]::ProcessorCount, 4)
}
