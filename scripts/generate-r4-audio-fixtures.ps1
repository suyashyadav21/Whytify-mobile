[CmdletBinding()]
param(
    [string]$FfmpegPath,
    [string]$FfprobePath
)

$ErrorActionPreference = "Stop"

if (-not $FfmpegPath) {
    $ffmpegCommand = Get-Command ffmpeg.exe -ErrorAction SilentlyContinue
    if (-not $ffmpegCommand) { throw "FFmpeg is not installed or not on PATH. No files were created." }
    $FfmpegPath = $ffmpegCommand.Source
}
if (-not $FfprobePath) {
    $ffprobeCommand = Get-Command ffprobe.exe -ErrorAction SilentlyContinue
    if (-not $ffprobeCommand) { throw "FFprobe is not installed or not on PATH. No files were created." }
    $FfprobePath = $ffprobeCommand.Source
}
if (-not (Test-Path -LiteralPath $FfmpegPath -PathType Leaf)) { throw "FFmpeg path does not exist: $FfmpegPath" }
if (-not (Test-Path -LiteralPath $FfprobePath -PathType Leaf)) { throw "FFprobe path does not exist: $FfprobePath" }

$encoderOutput = (& $FfmpegPath -hide_banner -encoders 2>&1 | Out-String)
if ($LASTEXITCODE -ne 0) { throw "Could not inspect FFmpeg encoders." }
foreach ($encoder in @("flac", "aac", "libvorbis", "libopus", "pcm_s16le")) {
    if ($encoderOutput -notmatch "(?m)^\s*[A-Z\.]{6}\s+$([regex]::Escape($encoder))\s") {
        throw "FFmpeg encoder '$encoder' is unavailable. No files were created."
    }
}

$workspace = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$evidenceRoot = Join-Path $workspace "target\r4-evidence"
New-Item -ItemType Directory -Force -Path $evidenceRoot | Out-Null
$runName = "generated-audio-{0}-{1}" -f (Get-Date -Format "yyyyMMdd-HHmmss"), ([guid]::NewGuid().ToString("N").Substring(0, 8))
$outputDirectory = Join-Path $evidenceRoot $runName
New-Item -ItemType Directory -Path $outputDirectory | Out-Null

$commonArgs = @(
    "-hide_banner", "-loglevel", "error", "-nostdin", "-n",
    "-f", "lavfi", "-i", "sine=frequency=523.25:sample_rate=48000:duration=3",
    "-map_metadata", "-1", "-metadata", "artist=Whytify R4 QA",
    "-metadata", "album=Whytify R4 Synthetic Acceptance",
    "-ar", "48000", "-ac", "2"
)

function Encode-Fixture([string]$Name, [string]$Title, [string[]]$CodecArgs) {
    $destination = Join-Path $outputDirectory $Name
    $arguments = $commonArgs + @("-metadata", "title=$Title") + $CodecArgs + @($destination)
    & $FfmpegPath @arguments
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $destination -PathType Leaf)) {
        throw "FFmpeg failed to create $Name. Partial files were retained in $outputDirectory for inspection."
    }
    return $destination
}

$fixtures = @(
    [pscustomobject]@{ name = "WhytifyR4_flac.flac"; codec = "flac"; container = "flac"; args = @("-c:a", "flac", "-compression_level", "5"); tags = $true },
    [pscustomobject]@{ name = "WhytifyR4_aac.aac"; codec = "aac"; container = "aac"; args = @("-c:a", "aac", "-b:a", "96k", "-f", "adts"); tags = $false },
    [pscustomobject]@{ name = "WhytifyR4_m4a.m4a"; codec = "aac"; container = "m4a"; args = @("-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart"); tags = $true },
    [pscustomobject]@{ name = "WhytifyR4_ogg.ogg"; codec = "vorbis"; container = "ogg"; args = @("-c:a", "libvorbis", "-q:a", "3", "-f", "ogg"); tags = $true },
    [pscustomobject]@{ name = "WhytifyR4_opus.opus"; codec = "opus"; container = "ogg"; args = @("-c:a", "libopus", "-b:a", "48k", "-vbr", "on", "-f", "ogg"); tags = $true },
    [pscustomobject]@{ name = "WhytifyR4_short.wav"; codec = "pcm_s16le"; container = "wav"; args = @("-c:a", "pcm_s16le", "-sample_fmt", "s16"); tags = $true }
)

$manifestFiles = @()
foreach ($fixture in $fixtures) {
    $title = "Whytify R4 Synthetic $($fixture.container.ToUpperInvariant())"
    $path = Encode-Fixture $fixture.name $title $fixture.args
    $probeArguments = @(
        "-v", "error",
        "-show_entries", "format=format_name,duration:format_tags=title,artist,album:stream=codec_name,sample_rate,channels:stream_tags=title,artist,album",
        "-of", "json", $path
    )
    $probeText = (& $FfprobePath @probeArguments 2>$null | Out-String)
    if ($LASTEXITCODE -ne 0) { throw "FFprobe could not read $($fixture.name)." }
    $probe = $probeText | ConvertFrom-Json
    $stream = @($probe.streams | Select-Object -First 1)[0]
    if (-not $stream -or $stream.codec_name -ne $fixture.codec) {
        throw "Codec verification failed for $($fixture.name): expected $($fixture.codec)."
    }
    # FFprobe reports tags differently for some containers. Ogg/Vorbis and
    # Ogg/Opus expose them on the audio stream, while other formats may expose
    # them at the container level.
    $tags = $probe.format.tags
    if (-not $tags -or -not $tags.title) { $tags = $stream.tags }
    if ([int]$stream.sample_rate -ne 48000 -or [int]$stream.channels -ne 2) {
        throw "Audio properties are unexpected for $($fixture.name)."
    }
    if ($probe.format.format_name -notmatch [regex]::Escape($fixture.container)) {
        throw "Container verification failed for $($fixture.name): $($probe.format.format_name)."
    }
    if ($fixture.tags -and $tags.title -ne $title) {
        throw "Metadata verification failed for $($fixture.name)."
    }
    $manifestFiles += [pscustomobject]@{
        file = $fixture.name
        codec = $stream.codec_name
        container = $probe.format.format_name
        durationSeconds = [double]$probe.format.duration
        sampleRate = [int]$stream.sample_rate
        channels = [int]$stream.channels
        title = if ($fixture.tags) { $tags.title } else { $title }
        artist = if ($fixture.tags) { $tags.artist } else { "Whytify R4 QA (sidecar; ADTS has no container tags)" }
        sizeBytes = (Get-Item -LiteralPath $path).Length
    }
}

$manifest = [pscustomobject]@{
    synthetic = $true
    source = "Generated 523.25 Hz sine tone; no sampled or copyrighted music"
    createdUtc = [DateTime]::UtcNow.ToString("o")
    files = $manifestFiles
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $outputDirectory "fixture-manifest.json") -Encoding UTF8
Write-Output "Verified synthetic fixtures: $outputDirectory"
$manifestFiles | Format-Table file, codec, container, durationSeconds, sampleRate, channels, sizeBytes -AutoSize
