[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("Prepare", "StageFixtures", "Capture", "HideFixture", "RestoreFixture", "ReleaseSafGrant", "WatchAdvance")]
    [string]$Action,
    [Parameter(Mandatory = $true)]
    [string]$Serial,
    [string]$RunManifest,
    [string]$FixtureDirectory,
    [string]$FixtureName,
    [ValidateRange(10, 120)]
    [int]$WatchSeconds = 30
)

$ErrorActionPreference = "Stop"
$script:PackageName = "com.suyashyadav21.whytify.poc"
$script:Adb = Join-Path $env:LOCALAPPDATA "Android\Sdk\platform-tools\adb.exe"
if (-not (Test-Path -LiteralPath $script:Adb -PathType Leaf)) {
    throw "ADB was not found at $script:Adb"
}

function Invoke-Adb([string[]]$Arguments) {
    $priorErrorActionPreference = $ErrorActionPreference
    try {
        # Windows PowerShell 5.1 may promote ordinary adb stderr progress text
        # (for example, `adb push`) to a terminating ErrorRecord when merged.
        $ErrorActionPreference = "Continue"
        $output = & $script:Adb -s $Serial @Arguments 2>&1
        $code = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $priorErrorActionPreference
    }
    if ($code -ne 0) {
        throw "ADB failed ($code): adb -s $Serial $($Arguments -join ' ')`n$($output -join "`n")"
    }
    return $output
}

function Test-RemoteFile([string]$Path) {
    & $script:Adb -s $Serial shell test -f $Path 2>$null | Out-Null
    return $LASTEXITCODE -eq 0
}

function Get-Setting([string]$Namespace, [string]$Name) {
    return ((Invoke-Adb @("shell", "settings", "get", $Namespace, $Name) | Out-String).Trim())
}

function Get-DeviceSettings {
    $displayDump = Invoke-Adb @("shell", "dumpsys", "display")
    $refresh = ($displayDump | Select-String "mDisplayModeSpecs=" | Select-Object -First 1).Line
    return [pscustomobject]@{
        capturedLocal = (Get-Date).ToString("o")
        serial = $Serial
        model = ((Invoke-Adb @("shell", "getprop", "ro.product.model") | Out-String).Trim())
        api = ((Invoke-Adb @("shell", "getprop", "ro.build.version.sdk") | Out-String).Trim())
        fontScale = Get-Setting "system" "font_scale"
        screenOffTimeout = Get-Setting "system" "screen_off_timeout"
        brightness = Get-Setting "system" "screen_brightness"
        brightnessMode = Get-Setting "system" "screen_brightness_mode"
        wmSize = ((Invoke-Adb @("shell", "wm", "size") | Out-String).Trim())
        wmDensity = ((Invoke-Adb @("shell", "wm", "density") | Out-String).Trim())
        refreshMode = $refresh
        bluetooth = Get-Setting "global" "bluetooth_on"
        wifi = Get-Setting "global" "wifi_on"
        mobileData = Get-Setting "global" "mobile_data"
        airplaneMode = Get-Setting "global" "airplane_mode_on"
        accessibilityEnabled = Get-Setting "secure" "accessibility_enabled"
        accessibilityServices = Get-Setting "secure" "enabled_accessibility_services"
        highTextContrast = Get-Setting "secure" "high_text_contrast_enabled"
        windowAnimation = Get-Setting "global" "window_animation_scale"
        transitionAnimation = Get-Setting "global" "transition_animation_scale"
        animatorDuration = Get-Setting "global" "animator_duration_scale"
        autoRotate = Get-Setting "system" "accelerometer_rotation"
        userRotation = Get-Setting "system" "user_rotation"
        developerSettings = Get-Setting "global" "development_settings_enabled"
        adbEnabled = Get-Setting "global" "adb_enabled"
        stayAwake = Get-Setting "global" "stay_on_while_plugged_in"
        showTouches = Get-Setting "system" "show_touches"
        pointerLocation = Get-Setting "system" "pointer_location"
    }
}

function Get-PermissionState {
    $dump = (Invoke-Adb @("shell", "dumpsys", "package", $script:PackageName) | Out-String)
    $match = [regex]::Match($dump, "android\.permission\.READ_MEDIA_AUDIO:\s*granted=(true|false)")
    if ($match.Success) { return $match.Groups[1].Value }
    return "unknown"
}

function Get-PlaybackSnapshot {
    $dump = (Invoke-Adb @("shell", "dumpsys", "media_session") | Out-String)
    $total = [regex]::Match($dump, "Total sessions:\s*(\d+)")
    $appStart = $dump.IndexOf("package=$($script:PackageName)")
    if (-not $total.Success -or [int]$total.Groups[1].Value -eq 0 -or $appStart -lt 0) {
        return [pscustomobject]@{
            sessionCount = if ($total.Success) { [int]$total.Groups[1].Value } else { -1 }
            appSession = $false
            state = "none"
            positionMs = $null
            title = $null
            queueSize = 0
            shuffle = $null
            repeat = $null
        }
    }
    $section = $dump.Substring($appStart, [Math]::Min(6000, $dump.Length - $appStart))
    $state = [regex]::Match($section, "state=PlaybackState\s*\{state=([A-Z_]+)\(\d+\),\s*position=(\d+)")
    $title = [regex]::Match($section, "android\.media\.metadata\.TITLE=([^,\r\n}]+)")
    $queue = [regex]::Match($section, "queueTitle=.*?size=(\d+)")
    $shuffle = [regex]::Match($section, "shuffle(?:Mode|Enabled)[=: ]+([A-Za-z0-9_]+)", "IgnoreCase")
    $repeat = [regex]::Match($section, "repeat(?:Mode)[=: ]+([A-Za-z0-9_]+)", "IgnoreCase")
    return [pscustomobject]@{
        sessionCount = [int]$total.Groups[1].Value
        appSession = $true
        state = if ($state.Success) { $state.Groups[1].Value } else { "unknown" }
        positionMs = if ($state.Success) { [long]$state.Groups[2].Value } else { $null }
        title = if ($title.Success) { $title.Groups[1].Value.Trim() } else { $null }
        queueSize = if ($queue.Success) { [int]$queue.Groups[1].Value } else { $null }
        shuffle = if ($shuffle.Success) { $shuffle.Groups[1].Value } else { $null }
        repeat = if ($repeat.Success) { $repeat.Groups[1].Value } else { $null }
    }
}

function Read-RunManifest {
    if (-not $RunManifest) { throw "-RunManifest is required for action $Action." }
    $resolved = (Resolve-Path -LiteralPath $RunManifest).Path
    $manifest = Get-Content -LiteralPath $resolved -Raw | ConvertFrom-Json
    if ($manifest.serial -ne $Serial) { throw "Run manifest serial does not match -Serial." }
    return $manifest
}

function Save-Json([string]$Path, $Value) {
    $Value | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $Path -Encoding UTF8
}

switch ($Action) {
    "Prepare" {
        $state = (Invoke-Adb @("get-state") | Out-String).Trim()
        if ($state -ne "device") { throw "Expected device $Serial, got $state." }
        $installed = (Invoke-Adb @("shell", "pm", "path", $script:PackageName) | Out-String).Trim()
        if ($installed -notmatch "package:") { throw "Whytify is not installed; no changes were made." }
        if (-not $FixtureDirectory) {
            $evidenceRoot = Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")).Path "target\r4-evidence"
            $latest = Get-ChildItem -LiteralPath $evidenceRoot -Directory -Filter "generated-audio-*" |
                Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName "fixture-manifest.json") } |
                Sort-Object LastWriteTime -Descending | Select-Object -First 1
            if (-not $latest) { throw "No verified generated fixture directory was found." }
            $FixtureDirectory = $latest.FullName
        }
        $fixtureManifestPath = Join-Path $FixtureDirectory "fixture-manifest.json"
        if (-not (Test-Path -LiteralPath $fixtureManifestPath)) { throw "Fixture manifest is missing: $fixtureManifestPath" }
        $fixtureManifest = Get-Content -LiteralPath $fixtureManifestPath -Raw | ConvertFrom-Json
        $fixtures = @($fixtureManifest.files | ForEach-Object { $_.file })
        if ($fixtures.Count -lt 6 -or @($fixtures | Where-Object { $_ -notmatch '^WhytifyR4_[A-Za-z0-9_]+\.(aac|flac|m4a|ogg|opus|wav)$' }).Count -gt 0) {
            throw "Fixture manifest does not contain the expected isolated R4 fixture set."
        }
        $root = Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")).Path "target\r4-evidence"
        $runId = "{0}_{1}" -f (Get-Date -Format "yyyyMMdd_HHmmss"), ([guid]::NewGuid().ToString("N").Substring(0, 10))
        $treeName = "WhytifyR4_Acceptance_$runId"
        $runDir = Join-Path $root "device-session-$runId"
        New-Item -ItemType Directory -Path $runDir | Out-Null
        $remoteDir = "/sdcard/Music/$treeName"
        $beforeSettings = Get-DeviceSettings
        $beforePermission = Get-PermissionState
        if ($beforePermission -eq "unknown") { throw "READ_MEDIA_AUDIO state could not be captured; no fixtures were staged." }
        $beforePlayback = Get-PlaybackSnapshot
        Save-Json (Join-Path $runDir "device-settings-before.json") $beforeSettings
        Save-Json (Join-Path $runDir "permissions-before.json") ([pscustomobject]@{ package = $script:PackageName; readMediaAudio = $beforePermission })
        Save-Json (Join-Path $runDir "playback-state-before.json") $beforePlayback
        $run = [pscustomobject]@{
            serial = $Serial
            package = $script:PackageName
            runId = $runId
            capturedLocal = (Get-Date).ToString("o")
            fixtureDirectory = (Resolve-Path -LiteralPath $FixtureDirectory).Path
            fixtureManifest = $fixtureManifestPath
            deviceTreeName = $treeName
            deviceDirectory = $remoteDir
            fixtureFiles = $fixtures
            settingsBeforePath = (Join-Path $runDir "device-settings-before.json")
            permissionBefore = $beforePermission
            playbackBefore = $beforePlayback
            evidenceDirectory = $runDir
        }
        $manifestPath = Join-Path $runDir "device-run.json"
        Save-Json $manifestPath $run
        Invoke-Adb @("shell", "mkdir", "-p", $remoteDir) | Out-Null
        foreach ($fixture in $fixtures) {
            $local = Join-Path $FixtureDirectory $fixture
            if (-not (Test-Path -LiteralPath $local -PathType Leaf)) { throw "Fixture listed in manifest is missing: $fixture" }
            Invoke-Adb @("push", $local, "$remoteDir/$fixture") | Out-Null
        }
        Write-Output "RUN_MANIFEST=$manifestPath"
        Write-Output "DEVICE_FIXTURE_DIRECTORY=$remoteDir"
        Write-Output "MEDIA_PERMISSION_BEFORE=$beforePermission"
        Write-Output ("PLAYBACK_BEFORE=" + ($beforePlayback | ConvertTo-Json -Compress))
        Write-Output "No manual timeout was started. Next, unlock the phone, open Whytify, and use Add folder to select only $remoteDir. Then return here and report the result."
    }
    "StageFixtures" {
        $run = Read-RunManifest
        foreach ($fixture in $run.fixtureFiles) {
            $local = Join-Path $run.fixtureDirectory $fixture
            if (-not (Test-Path -LiteralPath $local -PathType Leaf)) { throw "Fixture listed in the run manifest is missing: $fixture" }
            $remote = "$($run.deviceDirectory)/$fixture"
            if (Test-RemoteFile $remote) {
                Write-Output "ALREADY_STAGED=$fixture"
                continue
            }
            Invoke-Adb @("push", $local, $remote) | Out-Null
            if (-not (Test-RemoteFile $remote)) { throw "ADB reported success but the staged fixture is absent: $fixture" }
            Write-Output "STAGED=$fixture"
        }
    }
    "Capture" {
        $run = Read-RunManifest
        $runDir = $run.evidenceDirectory
        $afterSettings = Get-DeviceSettings
        $afterPermission = Get-PermissionState
        $afterPlayback = Get-PlaybackSnapshot
        $beforeSettings = Get-Content -LiteralPath $run.settingsBeforePath -Raw | ConvertFrom-Json
        $differences = @()
        foreach ($property in $beforeSettings.PSObject.Properties.Name) {
            if ($property -eq "capturedLocal") { continue }
            if ([string]$beforeSettings.$property -ne [string]$afterSettings.$property) {
                $differences += [pscustomobject]@{ setting = $property; before = $beforeSettings.$property; after = $afterSettings.$property }
            }
        }
        Save-Json (Join-Path $runDir "device-settings-after.json") $afterSettings
        Save-Json (Join-Path $runDir "device-settings-differences.json") $differences
        Save-Json (Join-Path $runDir "permissions-after.json") ([pscustomobject]@{ package = $script:PackageName; readMediaAudio = $afterPermission })
        Save-Json (Join-Path $runDir "playback-state-after.json") $afterPlayback
        Write-Output "SETTINGS_DIFFERENCES=$($differences.Count)"
        if ($differences.Count -gt 0) { $differences | Format-Table -AutoSize }
        Write-Output "MEDIA_PERMISSION_BEFORE=$($run.permissionBefore) AFTER=$afterPermission"
        Write-Output ("PLAYBACK_AFTER=" + ($afterPlayback | ConvertTo-Json -Compress))
    }
    "HideFixture" {
        $run = Read-RunManifest
        if ($FixtureName -notin $run.fixtureFiles) { throw "Fixture name is not in the run manifest." }
        $source = "$($run.deviceDirectory)/$FixtureName"
        $hidden = "$source.r4-hidden"
        if (-not (Test-RemoteFile $source) -or (Test-RemoteFile $hidden)) { throw "Expected visible fixture or hidden fixture state is incorrect." }
        Invoke-Adb @("shell", "mv", $source, $hidden) | Out-Null
        Write-Output "Only generated test fixture $FixtureName is temporarily hidden. After the UI reports it missing, run RestoreFixture before continuing."
    }
    "RestoreFixture" {
        $run = Read-RunManifest
        if ($FixtureName -notin $run.fixtureFiles) { throw "Fixture name is not in the run manifest." }
        $source = "$($run.deviceDirectory)/$FixtureName"
        $hidden = "$source.r4-hidden"
        if (-not (Test-RemoteFile $hidden)) { throw "The temporary hidden fixture does not exist." }
        if (Test-RemoteFile $source) { throw "Original fixture path is already occupied; refusing to overwrite." }
        Invoke-Adb @("shell", "mv", $hidden, $source) | Out-Null
        Write-Output "Restored generated test fixture $FixtureName. Refresh the selected source and verify recovery."
    }
    "ReleaseSafGrant" {
        $run = Read-RunManifest
        $packageDump = (Invoke-Adb @("shell", "dumpsys", "package", $script:PackageName) | Out-String)
        if ($packageDump -notmatch "(?is)flags=\[[^\]]*DEBUGGABLE") {
            throw "SAF test receiver is debug-only. The installed app is not debuggable; no grant was changed."
        }
        if ($run.deviceTreeName -notmatch '^WhytifyR4_Acceptance_[A-Za-z0-9_]{8,64}$') {
            throw "Run manifest test-tree name is not safe."
        }
        $fileArgs = @("shell", "am", "broadcast", "-n", "$($script:PackageName)/$($script:PackageName).R4SafGrantRevocationReceiver", "-a", "$($script:PackageName).action.R4_RELEASE_TEST_SAF_GRANT", "--es", "tree_name", $run.deviceTreeName, "--esa", "expected_files", ($run.fixtureFiles -join ","))
        $result = (Invoke-Adb $fileArgs | Out-String)
        if ($result -notmatch 'result=-1|result=1' -or $result -notmatch 'released') {
            throw "The debug helper rejected the test tree or did not confirm release. No other grants were targeted. Result: $result"
        }
        $path = Join-Path $run.evidenceDirectory "saf-grant-release.txt"
        Set-Content -LiteralPath $path -Value $result -Encoding UTF8
        Write-Output "SAF_TEST_GRANT_RELEASED=$($run.deviceTreeName)"
        Write-Output "After this, refresh the library to verify only this test source is missing; then reselect the same folder and verify recovery."
    }
    "WatchAdvance" {
        $run = Read-RunManifest
        Write-Output "Watching the already-started screen-off playback for $WatchSeconds seconds; no UI input is requested by this script."
        $samples = @()
        $deadline = [DateTime]::UtcNow.AddSeconds($WatchSeconds)
        while ([DateTime]::UtcNow -lt $deadline) {
            $state = Get-PlaybackSnapshot
            if ($state.title -and $state.title -like "Whytify R4 Synthetic *") {
                $samples += [pscustomobject]@{ at = (Get-Date).ToString("o"); title = $state.title; state = $state.state; positionMs = $state.positionMs }
            }
            Start-Sleep -Seconds 1
        }
        $distinct = @($samples | Select-Object -ExpandProperty title -Unique)
        $advances = $distinct.Count -ge 2 -and @($samples | Where-Object { $_.state -eq "PLAYING" }).Count -gt 0
        $result = [pscustomobject]@{ passed = $advances; sampleCount = $samples.Count; distinctTracks = $distinct; samples = $samples }
        Save-Json (Join-Path $run.evidenceDirectory "screen-off-advance.json") $result
        Write-Output ("SCREEN_OFF_ADVANCE=" + ($result | ConvertTo-Json -Compress -Depth 6))
        if (-not $advances) { throw "No transition between two synthetic R4 tracks was observed while playback state was PLAYING." }
    }
}
