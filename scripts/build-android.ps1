param(
    [switch]$Release
)

$ErrorActionPreference = "Stop"

$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
$env:NDK_HOME = "$env:ANDROID_HOME\ndk\28.2.13676358"
$env:ANDROID_NDK_HOME = $env:NDK_HOME
$env:JAVA_HOME = "C:\Program Files\Android\Android Studio\jbr"
$env:PATH = "$env:JAVA_HOME\bin;$env:ANDROID_HOME\platform-tools;$env:PATH"

$profileDir = if ($Release) { "release" } else { "debug" }
$dxArgs = @("build", "--android", "--target", "aarch64-linux-android")
if ($Release) { $dxArgs += "--release" }

Write-Host "==> Running dx $($dxArgs -join ' ')"
& dx @dxArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$appRoot = Join-Path $PSScriptRoot "..\target\dx\whytify\$profileDir\android\app"
$mainSrc = Join-Path $appRoot "app\src\main"
$proguardDst = Join-Path $appRoot "app\proguard-rules.pro"

# Overlay version-controlled Android Kotlin & raw audio resources onto generated Gradle project.
$ktSrc = Join-Path $PSScriptRoot "..\android\src\main\kotlin"
$rawSrc = Join-Path $PSScriptRoot "..\android\res\raw"
if (Test-Path $ktSrc) {
    Copy-Item -Path "$ktSrc\*" -Destination (Join-Path $mainSrc "kotlin") -Recurse -Force
}
$proguardSrc = Join-Path $PSScriptRoot "..\android\proguard-rules.pro"
Copy-Item -Path $proguardSrc -Destination $proguardDst -Force
if (Test-Path $rawSrc) {
    $rawDst = Join-Path $mainSrc "res\raw"
    New-Item -ItemType Directory -Force -Path $rawDst | Out-Null
    Copy-Item -Path "$rawSrc\*" -Destination $rawDst -Recurse -Force
}

# Bundle the fixed, data-only DOM dispatcher used by the native bridge.
$domAssets = Join-Path $PSScriptRoot "..\android\src\main\assets"
$assetsDst = Join-Path $mainSrc "assets"
New-Item -ItemType Directory -Force -Path $assetsDst | Out-Null
Copy-Item -Path "$domAssets\*" -Destination $assetsDst -Force

$manifestPath = Join-Path $mainSrc "AndroidManifest.xml"
$manifest = Get-Content $manifestPath -Raw
# Keep existing root-task behavior for launcher/session re-entry. The pinned host
# separately supports forced Activity destruction/recreation; singleTask is not that fix.
$manifest = [regex]::Replace(
    $manifest,
    '<activity\b[^>]*android:name="dev\.dioxus\.main\.MainActivity"[^>]*>',
    {
        param($activityMatch)
        $activity = $activityMatch.Value -replace '\sandroid:launchMode="[^"]*"', ''
        $activity.Replace('<activity', '<activity android:launchMode="singleTask"')
    }
)
if ($manifest -notmatch "WhytifyMediaService") {
    $injection = @"
        <service
            android:name="com.suyashyadav21.whytify.poc.WhytifyMediaService"
            android:exported="true"
            android:foregroundServiceType="mediaPlayback">
            <intent-filter>
                <action android:name="androidx.media3.session.MediaSessionService" />
            </intent-filter>
        </service>
        <activity
            android:name="com.suyashyadav21.whytify.poc.SafPickerActivity"
            android:exported="false"
            android:theme="@android:style/Theme.Translucent.NoTitleBar" />
    </application>
"@
    $manifest = $manifest -replace "</application>", $injection
}
Set-Content -Path $manifestPath -Value $manifest -Encoding UTF8

$gradlew = Join-Path $appRoot "gradlew.bat"
$gradleTask = if ($Release) { "assembleRelease" } else { "assembleDebug" }
Write-Host "==> Running Gradle $gradleTask"
Push-Location $appRoot
try {
    & $gradlew $gradleTask --no-daemon
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

$apkDir = Join-Path $appRoot "app\build\outputs\apk\$profileDir"
Get-ChildItem -Path $apkDir -Filter *.apk | Select-Object FullName, @{N="MB";E={[math]::Round($_.Length/1MB, 2)}}
