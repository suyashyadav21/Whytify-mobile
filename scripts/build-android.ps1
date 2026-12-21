param(
    [switch]$Release
)

$ErrorActionPreference = "Stop"

$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
$env:NDK_HOME = "$env:ANDROID_HOME\ndk\28.2.13676358"
$env:ANDROID_NDK_HOME = $env:NDK_HOME
$jdk17 = Get-ChildItem "C:\Program Files\Eclipse Adoptium" -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like "jdk-17*" } |
    Select-Object -First 1
if ($jdk17) {
    $env:JAVA_HOME = $jdk17.FullName
} elseif ($env:JAVA_HOME_17) {
    $env:JAVA_HOME = $env:JAVA_HOME_17
} else {
    $env:JAVA_HOME = "C:\Program Files\Android\Android Studio\jbr"
}
$env:PATH = "$env:JAVA_HOME\bin;$env:ANDROID_HOME\platform-tools;$env:PATH"
Write-Host "==> Using JAVA_HOME=$env:JAVA_HOME"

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

# R4-only SAF grant validation is compiled into debug builds only. It is kept
# out of the production source set and never exposed through the JNI bridge.
if (-not $Release) {
    $debugSrc = Join-Path $PSScriptRoot "..\android\src\debug\kotlin"
    $debugDst = Join-Path $appRoot "app\src\debug\java"
    if (Test-Path $debugSrc) {
        New-Item -ItemType Directory -Force -Path $debugDst | Out-Null
        Copy-Item -Path "$debugSrc\*" -Destination $debugDst -Recurse -Force
    }
    $debugManifestSrc = Join-Path $PSScriptRoot "..\android\src\debug\AndroidManifest.xml"
    if (Test-Path $debugManifestSrc) {
        $debugManifestDst = Join-Path $appRoot "app\src\debug\AndroidManifest.xml"
        New-Item -ItemType Directory -Force -Path (Split-Path $debugManifestDst) | Out-Null
        Copy-Item -LiteralPath $debugManifestSrc -Destination $debugManifestDst -Force
    }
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
$mainActivities = [regex]::Matches(
    $manifest,
    '<activity\b[^>]*android:name="dev\.dioxus\.main\.MainActivity"[^>]*>'
)
if ($mainActivities.Count -ne 1 -or $mainActivities[0].Value -notmatch 'android:launchMode="singleTask"') {
    throw "Generated Android manifest must contain exactly one MainActivity with android:launchMode=`"singleTask`"."
}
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
$writtenManifest = Get-Content $manifestPath -Raw
if ($writtenManifest -notmatch '<activity\b(?=[^>]*android:name="dev\.dioxus\.main\.MainActivity")(?=[^>]*android:launchMode="singleTask")[^>]*>') {
    throw "The generated Android manifest did not retain MainActivity's singleTask launch mode."
}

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
$apkFiles = @(Get-ChildItem -Path $apkDir -Filter *.apk)
if ($apkFiles.Count -eq 0) { throw "Gradle did not produce an APK in $apkDir." }
$aapt = Join-Path $env:ANDROID_HOME "build-tools\36.0.0\aapt.exe"
if (-not (Test-Path $aapt)) { throw "Android manifest verification requires aapt at $aapt." }
foreach ($apk in $apkFiles) {
    $manifestTree = @(& $aapt dump xmltree $apk.FullName AndroidManifest.xml)
    if ($LASTEXITCODE -ne 0) { throw "Could not inspect the packaged manifest in $($apk.Name)." }
    $mainIndex = -1
    for ($i = 0; $i -lt $manifestTree.Count; $i++) {
        if ($manifestTree[$i] -match 'android:name.*dev\.dioxus\.main\.MainActivity') {
            $mainIndex = $i
            break
        }
    }
    if ($mainIndex -lt 0) { throw "Packaged APK $($apk.Name) has no Dioxus MainActivity." }
    $endIndex = $manifestTree.Count
    for ($i = $mainIndex + 1; $i -lt $manifestTree.Count; $i++) {
        if ($manifestTree[$i] -match '^\s*E: activity\b') {
            $endIndex = $i
            break
        }
    }
    $mainActivityTree = $manifestTree[$mainIndex..($endIndex - 1)] -join "`n"
    if ($mainActivityTree -notmatch 'android:launchMode.*0x2') {
        throw "Packaged APK $($apk.Name) does not set MainActivity to singleTask."
    }
    $hasDebugSafHelper = ($manifestTree -join "`n") -match "R4SafGrantRevocationReceiver"
    if ($Release -and $hasDebugSafHelper) {
        throw "Release APK $($apk.Name) unexpectedly contains the debug-only SAF test receiver."
    }
    if (-not $Release -and -not $hasDebugSafHelper) {
        throw "Debug APK $($apk.Name) is missing the R4-only SAF test receiver."
    }
    Write-Host "Verified packaged MainActivity launchMode=singleTask in $($apk.Name)"
}
$apkFiles | Select-Object FullName, @{N="MB";E={[math]::Round($_.Length/1MB, 2)}}
