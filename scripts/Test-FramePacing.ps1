#requires -Version 7.4
# Deterministic checks for the trace reader. Requires neither a codec nor a GPU.
$ErrorActionPreference = 'Stop'
$reader = Join-Path $PSScriptRoot 'Get-FramePacing.ps1'
$file = [IO.Path]::GetTempFileName()
function Write-TestFrames([long[]]$Times, [string]$Extra = '') {
    $trace = foreach ($ms in $Times) {
        $timestamp = $ms * 1000000L
        "$timestamp value 0.010000 frame-duration"
        "$timestamp value 0.010000 frame-duration-approx"
        "$timestamp end video-draw"
        "$timestamp start video-flip"
        "$timestamp end video-flip"
    }
    [IO.File]::WriteAllLines($file, [string[]]($trace + $Extra))
}
function Expect-Rejection([hashtable]$Parameters, [string]$Reason) {
    try {
        $null = & $reader -Path $file @Parameters
    } catch {
        if ($_.Exception.Message -notlike "$Reason*") {throw}
        return
    }
    throw "Expected rejection for $Reason"
}
try {
    # 21 steady submissions. A single late completion affects p99 and the
    # mean rate without changing p95. The long startup gap stays separate.
    Write-TestFrames (@(0, 80) + @(100..119 | ForEach-Object {$_ * 10}) + @(1240))
    $r = & $reader -Path $file -ExpectedFrames 23 -MaximumP95FrameGapMs 10 -MinimumSubmissionFps 83.33 -MaximumSteadyFrameGapMs 50
    if ($r.SteadyGapSamples -ne 20 -or $r.SteadyP95FrameGapMs -ne 10 -or $r.SteadyP99FrameGapMs -ne 50 -or
        $r.LongestFrameGapMs -ne 920 -or $r.SteadyLongestFrameGapMs -ne 50 -or $r.SubmissionFpsAfterFirstSecond -ne 83.33) {
        throw 'Unexpected interval or percentile result.'
    }
    Expect-Rejection @{MinimumSubmissionFps=83.334} 'Submission rate check'
    Expect-Rejection @{MaximumP95FrameGapMs=9.99} 'Frame gap check'
    Expect-Rejection @{MaximumP95FrameGapMs=10; MaximumSteadyFrameGapMs=49.999} 'Longest steady gap check'
    Expect-Rejection @{ExpectedFrames=22} 'Frame check'
    Expect-Rejection @{ExpectedFrames=23; EngineDrops=1} 'Frame check'
    Write-TestFrames @(0, 10, 20) '9000000 event drop-vo'
    Expect-Rejection @{ExpectedFrames=3} 'Frame check'
    $short = & $reader -Path $file
    if ($short.SubmissionFps -ne 100 -or $null -ne $short.SteadyP95FrameGapMs -or $short.TraceRendererDrops -ne 1) {
        throw 'Short clips have no steady window.'
    }
    Expect-Rejection @{MinimumSubmissionFps=1} 'Submission rate check'
    Expect-Rejection @{MaximumP95FrameGapMs=1000} 'Frame gap check'
    Expect-Rejection @{MaximumSteadyFrameGapMs=1000} 'Longest steady gap check'
    Write-TestFrames @(20, 15, 30)
    Expect-Rejection @{} 'Renderer trace timestamps'
    Write-TestFrames @(0)
    Expect-Rejection @{} 'Too few completed'
    Write-Output 'Frame counts, rate, startup, frame gaps and rejection checks passed.'
} finally {
    [IO.File]::Delete($file)
}
