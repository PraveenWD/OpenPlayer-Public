#requires -Version 7.4
# Measure the native decoder in an isolated process. -WithInterface also opens
# a visible app window. The database and interface profile are temporary.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Sample,
    [string]$Runtime = 'local/deps/mpv',
    [ValidateRange(7,600)][int]$Seconds = 24,
    [switch]$LowMemory,
    [switch]$DirectGpu,
    [switch]$Software,
    [switch]$WithInterface,
    [ValidateSet("Auto","On","Off")][string]$Deinterlace='Auto',
    [ValidateRange(0.25,4)][double]$Rate=1.0,
    # Independent of frame counts. A late picture can have no discarded frames.
    [ValidateRange(0,60000)][double]$MaximumP95SyncMs,
    # Reject a single sampled outlier, even when the percentile is within budget.
    [ValidateRange(0,60000)][double]$MaximumSyncMs,
    [ValidateSet("Keep","Auto","Device")][string]$Timing='Keep',
    # Supply an independently counted frame total for a complete, linear clip.
    # Any missing submission, redraw or decoder/renderer drop fails the check.
    [ValidateRange(1,2147483647)][int]$ExpectedFrames,
    # These independent cadence checks are opt-in for constant frame rate clips.
    [ValidateRange(0.01,1000)][double]$MinimumSubmissionFps,
    [ValidateRange(0.01,60000)][double]$MaximumP95FrameGapMs,
    [ValidateRange(0.01,60000)][double]$MaximumSteadyFrameGapMs,
    # Optional native trace. Each completed video-flip is a renderer submission.
    # A monitor can display fewer images than the application submits.
    [switch]$TraceFrames,
    [ValidateSet("Device","Fixed","Tracked")][string]$Spatial='Device',
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) {throw 'The decoder probe requires Windows.'}
if ($Software -and $DirectGpu) {throw 'Choose one decoder for the measurement.'}
$trace = $TraceFrames.IsPresent -or $ExpectedFrames -gt 0 -or
    $MinimumSubmissionFps -gt 0 -or $MaximumP95FrameGapMs -gt 0 -or $MaximumSteadyFrameGapMs -gt 0
$clip = (Get-Item -LiteralPath $Sample -ErrorAction Stop)
$directory = (Resolve-Path -LiteralPath $Runtime).Path
if ($clip.PSIsContainer -or $clip.FullName.StartsWith('\\')) {throw 'Select a local test file.'}
if (!(Test-Path -LiteralPath (Join-Path $directory 'libmpv-2.dll') -PathType Leaf)) {
    throw 'Set -Runtime to the folder containing the extracted player libraries.'
}
$root = Split-Path -Parent $PSScriptRoot
$initialFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    $env:CARGO_ENCODED_RUSTFLAGS = & (Join-Path $PSScriptRoot 'Get-RustBuildFlags.ps1')
    $options = @('test','--no-run','--release','--locked','--bin','open-player','-j','2','--message-format=json-render-diagnostics')
    if ($Offline) {$options += '--offline'}
    $result = & cargo @options | ForEach-Object {$_ | ConvertFrom-Json} |
        Where-Object {$_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'open-player' -and $_.executable}
    if ($LASTEXITCODE -or !$result) {throw 'Could not build the native playback test.'}
    $probe = ($result | Select-Object -Last 1).executable
    $logs = New-Item -ItemType Directory -Force -Path 'local/measurements'
    $name = Join-Path $logs.FullName ([guid]::NewGuid().ToString('N'))
    $vars = @{
        OPEN_PLAYER_SAMPLE = $clip.FullName
        OPEN_PLAYER_PROBE_DEINTERLACE = $Deinterlace
        OPEN_PLAYER_RUNTIME_DIR = $directory
        OPEN_PLAYER_PROBE_SECONDS = [string]$Seconds
        OPEN_PLAYER_PROBE_LOW_MEMORY = if ($LowMemory) {'1'} else {$null}
        OPEN_PLAYER_PROBE_SILENT = '1'
        OPEN_PLAYER_PROBE_INTERFACE = if ($WithInterface) {'1'} else {$null}
        OPEN_PLAYER_FRAME_TRACE = if ($trace) {"$name.frames"} else {$null}
        OPEN_PLAYER_PROBE_TIMING = $Timing.ToLowerInvariant()
        OPEN_PLAYER_PROBE_DIRECT = if ($DirectGpu) {'1'} else {$null}
        OPEN_PLAYER_PROBE_SOFTWARE = if ($Software) {'1'} else {$null}
        OPEN_PLAYER_PROBE_RATE = $Rate.ToString([Globalization.CultureInfo]::InvariantCulture)
        OPEN_PLAYER_PROBE_SPATIAL = $Spatial.ToLowerInvariant()
        OPEN_PLAYER_CHECK_CONTROLS = $null
        OPEN_PLAYER_ROOM_TEST = $null
        OPEN_PLAYER_TEST_PNG = $null
        OPEN_PLAYER_CAPTIONS = $null
    }
    $p = Start-Process -FilePath $probe -ArgumentList @('desktop::tests::decoder_probe','--exact','--ignored','--nocapture') -Environment $vars -WindowStyle Hidden -PassThru -RedirectStandardOutput "$name.log" -RedirectStandardError "$name.err"
    $samplerStart = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $samples = [Collections.Generic.List[object]]::new()
    $counterList = [Collections.Generic.List[object]]::new()
    $checkedGpu = $false
    try {
        while (!$p.WaitForExit(500)) {
            $ms = $watch.Elapsed.TotalMilliseconds
            # Stop only the probe process started above if the decoder fails to close.
            if ($ms -gt ($Seconds+35)*1000) {
                if (!$p.HasExited) {$p.Kill()}
                throw "Playback test timed out. See $name.err"
            }
            if ($ms -lt 2500 -or $ms -gt ($Seconds-0.5)*1000) {continue}
            if (!$checkedGpu) {
                $checkedGpu = $true
                # Some Windows drivers expose no per-process video counters.
                try {
                    $category = [Diagnostics.PerformanceCounterCategory]::new('GPU Engine')
                    foreach ($instance in $category.GetInstanceNames()) {
                        if ($instance -like "pid_$($p.Id)_*engtype_VideoDecode*") {
                            $engine = [Diagnostics.PerformanceCounter]::new('GPU Engine','Utilization Percentage',$instance,$true)
                            $null = $engine.NextValue()
                            $counterList.Add($engine)
                        }
                    }
                } catch {Write-Verbose 'Video decode counters unavailable.'}
                continue
            }
            $p.Refresh()
            if ($p.HasExited) {break}
            $utilization = foreach ($counter in $counterList) {
                try {$counter.NextValue()} catch {Write-Verbose 'Counter went away.'}
            }
            $samples.Add([pscustomobject]@{
                Milliseconds = $watch.Elapsed.TotalMilliseconds
                Cpu = $p.TotalProcessorTime.TotalMilliseconds
                Resident = $p.WorkingSet64 / 1MB
                Private = $p.PrivateMemorySize64 / 1MB
                VideoDecode = ($utilization | Measure-Object -Maximum).Maximum
            })
        }
        $p.WaitForExit()
        if ($p.ExitCode) {throw "Decoder probe failed. See $name.err"}
    } finally {
        foreach ($counter in $counterList) {$counter.Dispose()}
        $p.Dispose()
    }
    $log = Get-Content -LiteralPath "$name.log"
    $start = $log | Where-Object {$_ -match '^probe_start_ms=[0-9]+$'} | Select-Object -First 1
    if (!$start) {throw 'Missing playback start marker.'}
    $offset = [long]($start -split '=',2)[1] - $samplerStart
    $frames = @($log | Where-Object {$_ -match '^elapsed_ms='} | ForEach-Object {
        $when,$data = $_ -split ' ',2
        $status = $data | ConvertFrom-Json
        if ($status.width -gt 0) {
            $status | Add-Member -NotePropertyName ElapsedMs -NotePropertyValue ([long]($when -split '=',2)[1])
            $status
        }
    })
    $playing = @($frames | Where-Object {$_.state -eq 'playing'})
    if (!$playing.Count) {throw 'No active playback interval.'}
    if ($frames.state -contains 'paused') {
        throw "Playback was paused during the timing check. The interrupted sample cannot be scored. See $name.log"
    }
    $last = $frames[-1]
    $firstActive = $offset + $playing[0].ElapsedMs
    $lastActive = $offset + $playing[-1].ElapsedMs
    $samples | Export-Csv -LiteralPath "$name.csv"
    # Exclude WebView startup, decoder teardown and time outside the file.
    $samples = @($samples | Where-Object {$_.Milliseconds -ge $firstActive -and $_.Milliseconds -le $lastActive})
    if ($samples.Count -lt 2) {throw 'Use a longer sample for resource measurements.'}
    $pacing = $null
    if ($trace) {
        if ($null -eq $last.renderer_drops -or $null -eq $last.decoder_drops -or $null -eq $last.lost) {
            throw 'The playback engine did not provide both drop counters. Cannot verify frame loss.'
        }
        $checks = @{Path="$name.frames"; EngineDrops=$last.lost}
        foreach ($key in 'ExpectedFrames','MinimumSubmissionFps','MaximumP95FrameGapMs','MaximumSteadyFrameGapMs') {
            if ($PSBoundParameters.ContainsKey($key)) {$checks[$key] = $PSBoundParameters[$key]}
        }
        $pacing = & (Join-Path $PSScriptRoot 'Get-FramePacing.ps1') @checks
    }
    $signedSync = @($playing | Where-Object {$_.time -ge 1500 -and $null -ne $_.av_sync_ms} |
        ForEach-Object {[double]$_.av_sync_ms} | Sort-Object)
    $sync = @($signedSync | ForEach-Object {[math]::Abs($_)} | Sort-Object)
    $audioPositions = @($playing | Where-Object {$null -ne $_.audio_pts_ms} | ForEach-Object {$_.audio_pts_ms})
    $p95 = if ($sync.Count) {$sync[[math]::Ceiling($sync.Count*.95)-1]}
    if ($PSBoundParameters.ContainsKey('MaximumP95SyncMs') -and
            ($null -eq $p95 -or $p95 -gt $MaximumP95SyncMs)) {
        throw "A/V sync check failed. Observed p95 $p95 ms from $($sync.Count) samples. Limit $MaximumP95SyncMs ms. See $name.log"
    }
    $peak = if ($sync.Count) {$sync[-1]}
    if ($PSBoundParameters.ContainsKey('MaximumSyncMs') -and
            ($null -eq $peak -or $peak -gt $MaximumSyncMs)) {
        throw "Peak A/V sync check failed. Largest sample $peak ms from $($sync.Count) samples. Limit $MaximumSyncMs ms. See $name.log"
    }
    $wall = $samples[-1].Milliseconds - $samples[0].Milliseconds
    $cpu = ($samples[-1].Cpu - $samples[0].Cpu) / $wall
    $gpu = ($samples.VideoDecode | Where-Object {$null -ne $_} | Measure-Object -Average).Average
    [pscustomobject]@{
        Video = "$($last.width)x$($last.height)"
        WithInterface = $WithInterface.IsPresent
        LowMemory = $LowMemory.IsPresent
        DirectGpuRequested = $DirectGpu.IsPresent
        SoftwareRequested = $Software.IsPresent
        DeinterlaceRequested = $Deinterlace
        ExpectedFrames = if ($ExpectedFrames) {$ExpectedFrames}
        TimingRequested = $Timing
        PlaybackRate = $Rate
        SourceFps = [math]::Round($last.source_fps,2)
        OutputHz = [math]::Round($last.display_fps,3)
        FrameTiming = $last.frame_timing
        SyncRecoveryObserved = $frames.frame_timing -contains 'Catching up to audio'
        RenderQueueFrames = $pacing.RenderQueueFrames
        DrawnFrames = $pacing.DrawnFrames
        SubmittedFrames = $pacing.SubmittedFrames
        TraceRendererDrops = $pacing.TraceRendererDrops
        SubmissionFps = $pacing.SubmissionFps
        SubmissionFpsAfterFirstSecond = $pacing.SubmissionFpsAfterFirstSecond
        LongestFrameGapMs = $pacing.LongestFrameGapMs
        SteadyGapSamples = $pacing.SteadyGapSamples
        SteadyP95FrameGapMs = $pacing.SteadyP95FrameGapMs
        SteadyP99FrameGapMs = $pacing.SteadyP99FrameGapMs
        SteadyLongestFrameGapMs = $pacing.SteadyLongestFrameGapMs
        PixelFormat = $last.pixel_format
        Source = $last.transfer
        Renderer = $last.target_transfer
        Audio = $last.audio_source
        AudioOutput = $last.audio_output
        SpatialMode = $last.spatial
        AudioDriver = $last.audio_driver
        AudioClockSamples = $audioPositions.Count
        AudioClockAdvanceMs = if ($audioPositions.Count -gt 1) {$audioPositions[-1] - $audioPositions[0]}
        SyncSamples = $sync.Count
        MinimumSignedSyncMs = if ($sync.Count) {[math]::Round($signedSync[0],3)}
        MaximumSignedSyncMs = if ($sync.Count) {[math]::Round($signedSync[-1],3)}
        MedianAbsSyncMs = if ($sync.Count) {[math]::Round(($sync[[math]::Floor(($sync.Count-1)/2)]+$sync[[math]::Floor($sync.Count/2)])/2,2)}
        P95AbsSyncMs = if ($null -ne $p95) {[math]::Round($p95,2)}
        PeakAbsSyncMs = if ($null -ne $peak) {[math]::Round($peak,3)}
        Decoder = $last.decoder
        MediaClockMs = $last.time
        FirstPlayingReportMs = $playing[0].ElapsedMs
        LastMeasuredSpeed = $playing[-1].measured_speed
        DroppedFrames = $last.lost
        DecoderDrops = $last.decoder_drops
        RendererDrops = $last.renderer_drops
        Samples = $samples.Count
        MeasuredSeconds = [math]::Round($wall/1000,2)
        MeanResidentMiB = [math]::Round(($samples.Resident | Measure-Object -Average).Average,1)
        MeanPrivateMiB = [math]::Round(($samples.Private | Measure-Object -Average).Average,1)
        CpuPercentOfMachine = [math]::Round(100*$cpu/[Environment]::ProcessorCount,2)
        BusiestVideoDecodeEnginePercent = if ($null -ne $gpu) {[math]::Round($gpu,2)}
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $initialFlags
    Pop-Location
}
