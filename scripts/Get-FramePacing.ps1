#requires -Version 7.4
# Count completed renderer submissions. The first second participates in
# whole-file checks, but is kept separate from steady playback cadence.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Path,
    [ValidateRange(1,2147483647)][int]$ExpectedFrames,
    [ValidateRange(0,2147483647)][int]$EngineDrops = 0,
    [ValidateRange(0.01,1000)][double]$MinimumSubmissionFps,
    [ValidateRange(0.01,60000)][double]$MaximumP95FrameGapMs,
    [ValidateRange(0.01,60000)][double]$MaximumSteadyFrameGapMs
)

$ErrorActionPreference = 'Stop'
$trace = Get-Item -LiteralPath $Path
$drawn = $queued = $submitted = $traceDrops = $steadyCount = 0
$firstNs = $lastNs = $steadyNs = $longestNs = 0L
$gaps = [Collections.Generic.List[long]]::new()
$inputLog = [IO.File]::OpenText($trace.FullName)
try {
    while ($null -ne ($line = $inputLog.ReadLine())) {
        if ($line.EndsWith(' end video-flip')) {
            $ns = [long]($line.Split(' ',2)[0])
            if ($submitted -eq 0) {
                $firstNs = $ns
            } else {
                if ($ns -lt $lastNs) {throw 'Renderer trace timestamps moved backwards.'}
                $longestNs = [math]::Max($longestNs, ($ns - $lastNs))
            }
            if ($ns - $firstNs -ge 1000000000L) {
                if ($steadyCount -eq 0) {
                    $steadyNs = $ns
                } else {
                    $gaps.Add($ns - $lastNs)
                }
                $steadyCount++
            }
            $submitted++
            $lastNs = $ns
        } elseif ($line.EndsWith(' end video-draw')) {
            $drawn++
        } elseif ($line.EndsWith(' frame-duration')) {
            $queued++
        } elseif ($line.EndsWith(' drop-vo')) {
            $traceDrops++
        }
    }
} finally {
    $inputLog.Dispose()
}

if ($submitted -lt 2 -or $lastNs -le $firstNs) {throw 'Too few completed video submissions.'}
if ($ExpectedFrames -gt 0 -and ($ExpectedFrames -ne $queued -or $ExpectedFrames -ne $drawn -or
    $ExpectedFrames -ne $submitted -or $traceDrops -ne 0 -or $EngineDrops -ne 0)) {
    throw "Frame check failed. Expected $ExpectedFrames, queued $queued, drew $drawn, submitted $submitted, engine drops $EngineDrops, trace drops $traceDrops. See $Path"
}
$steadyRate = $p95Gap = $p99Gap = $maxGap = $null
if ($gaps.Count -and $lastNs -gt $steadyNs) {
    $steadyRate = $gaps.Count * 1e9 / ($lastNs - $steadyNs)
    $gaps.Sort()
    $p95Gap = $gaps[[math]::Ceiling($gaps.Count*.95)-1] / 1e6
    $p99Gap = $gaps[[math]::Ceiling($gaps.Count*.99)-1] / 1e6
    $maxGap = $gaps[$gaps.Count-1] / 1e6
}
# Compare raw values so rounding cannot turn a miss into a pass.
if ($PSBoundParameters.ContainsKey('MinimumSubmissionFps') -and
    ($null -eq $steadyRate -or $steadyRate -lt $MinimumSubmissionFps)) {
    throw "Submission rate check failed. Observed $steadyRate fps, minimum $MinimumSubmissionFps fps. See $Path"
}
if ($PSBoundParameters.ContainsKey('MaximumP95FrameGapMs') -and
    ($null -eq $p95Gap -or $p95Gap -gt $MaximumP95FrameGapMs)) {
    throw "Frame gap check failed. Observed p95 $p95Gap ms, limit $MaximumP95FrameGapMs ms. See $Path"
}

if ($PSBoundParameters.ContainsKey('MaximumSteadyFrameGapMs') -and
    ($null -eq $maxGap -or $maxGap -gt $MaximumSteadyFrameGapMs)) {
    throw "Longest steady gap check failed. Observed $maxGap ms, limit $MaximumSteadyFrameGapMs ms. See $Path"
}

[pscustomobject]@{
    RenderQueueFrames = $queued
    DrawnFrames = $drawn
    SubmittedFrames = $submitted
    TraceRendererDrops = $traceDrops
    SubmissionFps = [math]::Round(($submitted-1)*1e9/($lastNs-$firstNs),2)
    SubmissionFpsAfterFirstSecond = if ($null -ne $steadyRate) {[math]::Round($steadyRate,2)}
    LongestFrameGapMs = [math]::Round($longestNs/1e6,3)
    SteadyGapSamples = $gaps.Count
    SteadyP95FrameGapMs = if ($null -ne $p95Gap) {[math]::Round($p95Gap,3)}
    SteadyP99FrameGapMs = if ($null -ne $p99Gap) {[math]::Round($p99Gap,3)}
    SteadyLongestFrameGapMs = if ($null -ne $maxGap) {[math]::Round($maxGap,3)}
}
