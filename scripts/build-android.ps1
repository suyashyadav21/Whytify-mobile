param(
    [switch]$Release,
    [switch]$LifecycleDiagnostics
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
# C03: Clear stale overlaid PNG launchers before `dx` invokes Gradle internally, avoiding
# duplicate resource errors against Dioxus's generated `ic_launcher.webp` files.
$preResDir = Join-Path $PSScriptRoot "..\target\dx\whytify\$profileDir\android\app\app\src\main\res"
if (Test-Path $preResDir) {
    Get-ChildItem -Path $preResDir -Filter "ic_launcher.png" -Recurse -ErrorAction SilentlyContinue | Remove-Item -Force
}
$dxArgs = @("build", "--android", "--target", "aarch64-linux-android")
if ($Release) { $dxArgs += "--release" }
if ($LifecycleDiagnostics) { $dxArgs += @("--features", "lifecycle-diagnostics") }

Write-Host "==> Running dx $($dxArgs -join ' ')"
# BUILD01: Prevent `dx build`'s internal Gradle invocation from spawning a persistent GradleDaemon
# that inherits stdout/stderr pipes and hangs `Tee-Object` callers waiting for EOF.
$hadGradleOpts = Test-Path Env:GRADLE_OPTS
$prevGradleOpts = if ($hadGradleOpts) { $env:GRADLE_OPTS } else { $null }
$dxExit = 1
try {
    if ([string]::IsNullOrWhiteSpace($prevGradleOpts)) {
        $env:GRADLE_OPTS = "-Dorg.gradle.daemon=false"
    } elseif ($prevGradleOpts -notmatch '(^|\s)-Dorg\.gradle\.daemon=') {
        $env:GRADLE_OPTS = "$prevGradleOpts -Dorg.gradle.daemon=false"
    }
    & dx @dxArgs
    $dxExit = $LASTEXITCODE
} finally {
    if ($hadGradleOpts) {
        $env:GRADLE_OPTS = $prevGradleOpts
    } else {
        Remove-Item Env:GRADLE_OPTS -ErrorAction SilentlyContinue
    }
}
if ($dxExit -ne 0) { exit $dxExit }

$appRoot = Join-Path $PSScriptRoot "..\target\dx\whytify\$profileDir\android\app"
$mainSrc = Join-Path $appRoot "app\src\main"
$proguardDst = Join-Path $appRoot "app\proguard-rules.pro"

# Overlay version-controlled Android Kotlin & raw audio resources onto generated Gradle project.
$ktSrc = Join-Path $PSScriptRoot "..\android\src\main\kotlin"
$rawSrc = Join-Path $PSScriptRoot "..\android\res\raw"
if (Test-Path $ktSrc) {
    Copy-Item -Path "$ktSrc\*" -Destination (Join-Path $mainSrc "kotlin") -Recurse -Force
}
# Dioxus can reuse its generated project. Remove our exact diagnostic-only hook
# before either build so ordinary Release builds cannot inherit a previous hook.
$diagChrome = Join-Path $mainSrc 'kotlin\dev\dioxus\main\RustWebChromeClient.kt'
$chromeNeedle = 'override fun onConsoleMessage(consoleMessage: ConsoleMessage): Boolean {'
$chromeText = Get-Content -LiteralPath $diagChrome -Raw
$oldHook = '(?ms)^[ \t]*val diagnosticMessage = consoleMessage\.message\(\) \?: ""\r?\n[ \t]*if \(diagnosticMessage\.matches\(Regex\("R7DIAG_JS [^\r\n]*"\)\)(?: \|\|\r?\n[ \t]*diagnosticMessage\.matches\(Regex\("R7DIAG_ACK [^\r\n]*"\)\))?\) \{\r?\n[ \t]*(?:android\.util\.Log\.i\("R7DiagWeb", diagnosticMessage\)|com\.suyashyadav21\.whytify\.poc\.WhytifyAudioBridge\.diagnosticWeb\(diagnosticMessage\))\r?\n[ \t]*return true\r?\n[ \t]*\}\r?\n'
$chromeText = [regex]::Replace($chromeText, $oldHook, '')
if ($chromeText.Contains('R7DiagWeb') -or $chromeText.Contains('diagnosticWeb')) { throw 'Unrecognized diagnostic hook remains in generated WebChromeClient.' }
if (([regex]::Matches($chromeText, [regex]::Escape($chromeNeedle))).Count -ne 1) { throw 'Console hook anchor not found exactly once.' }
if (-not $LifecycleDiagnostics) {
    [System.IO.File]::WriteAllText($diagChrome, $chromeText, [System.Text.UTF8Encoding]::new($false))
}
if ($LifecycleDiagnostics) {
    $diagJsRegex = 'R7DIAG_JS seq=[0-9]+ kind=(visible|hidden|dom_frame|ui_click|ui_pointerup) rev=[0-9]+ mono_ms=[0-9]+'
    $diagAckRegex = 'R7DIAG_ACK seq=[0-9]+ kind=(vis_chg|ws_open|ws_auth|ws_auth_fail|ws_close|ws_err|blob_rx|conv_start|conv_done|conv_err|raf_sched|flush_start|flush_done|run_err|ack_send|ack_ok|ack_fail|ack_closed) rs=[0-9]+ sock=[0-9]+ mono_ms=[0-9]+'
    $diagBridge = Join-Path $mainSrc "kotlin\com\suyashyadav21\whytify\poc\WhytifyAudioBridge.kt"
    $diagText = Get-Content -LiteralPath $diagBridge -Raw
    $diagDecl = @'
private var diagnosticCount = 0
    private val diagnosticExecutor = java.util.concurrent.ThreadPoolExecutor(
        1, 1, 10, java.util.concurrent.TimeUnit.SECONDS,
        java.util.concurrent.ArrayBlockingQueue<Runnable>(128),
        java.util.concurrent.ThreadPoolExecutor.DiscardPolicy()
    ).apply { allowCoreThreadTimeOut(true) }
    fun diagnosticWeb(message: String) {
        if (!recordWebDiag(message)) return
        diagnosticExecutor.execute { Log.i("R7DiagWeb", message) }
    }
    private fun diagnostic(kind: String, generation: Long = 0, reason: Int = 0) {
        if (diagnosticCount >= 2048) return
        diagnosticCount++
        val message = "seq=$diagnosticCount mono_ms=${android.os.SystemClock.elapsedRealtime()} kind=$kind gen=$generation reason=$reason"
        diagnosticExecutor.execute { Log.i("R7DiagNative", message) }
    }
'@
    $diagDumpDecl = @'
    @JvmStatic
    external fun nativeDumpHostDiagnostics(): String

    private val webDiagRing = ArrayDeque<String>(64)
    private val webDiagJsRegex = Regex("__R7_JS_REGEX__")
    private val webDiagAckRegex = Regex("__R7_ACK_REGEX__")

    fun recordWebDiag(message: String): Boolean {
        if (!message.matches(webDiagJsRegex) && !message.matches(webDiagAckRegex)) return false
        synchronized(webDiagRing) {
            if (webDiagRing.size >= 64) webDiagRing.removeFirst()
            webDiagRing.addLast(message)
        }
        return true
    }

    fun dumpDiagnostics(): String {
        val sb = StringBuilder()
        sb.append("=== Whytify Host Diagnostics ===\n")
        try {
            sb.append(nativeDumpHostDiagnostics())
        } catch (t: Throwable) {
            sb.append("nativeDumpHostDiagnostics error: ${t.javaClass.simpleName}\n")
        }
        sb.append("=== Web/Ack Ring (last 64) ===\n")
        synchronized(webDiagRing) {
            for (line in webDiagRing) {
                sb.append(line).append('\n')
            }
        }
        return sb.toString()
    }
'@.Replace('__R7_JS_REGEX__', $diagJsRegex).Replace('__R7_ACK_REGEX__', $diagAckRegex)
    $diagReplacements = @{
        '// R7DIAG_DECL' = $diagDecl
        '// R7DIAG_DUMP_DECL' = $diagDumpDecl
        '// R7DIAG_RESUME' = 'diagnostic("activity_resume", currentGen)'
        '// R7DIAG_DESTROY' = 'if (activity.javaClass.name == "dev.dioxus.main.MainActivity") diagnostic("activity_destroy", currentGen)'
        '// R7DIAG_CREATE' = 'if (a.javaClass.name == "dev.dioxus.main.MainActivity") diagnostic("activity_create", currentGen)'
        '// R7DIAG_START' = 'if (a.javaClass.name == "dev.dioxus.main.MainActivity") diagnostic("activity_start", currentGen)'
        '// R7DIAG_PAUSE' = 'diagnostic("activity_pause", currentGen)'
        '// R7DIAG_STOP' = 'diagnostic("activity_stop", currentGen)'
        '// R7DIAG_PLAY_WHEN_READY' = 'diagnostic(if (playWhenReady) "native_play" else "native_pause", currentGen, reason)'
        '// R7DIAG_COMPLETED_PRUNED' = 'diagnostic("completed_items_pruned", currentGen, activeIdx)'
        '// R7DIAG_NEXT_STAGED' = 'diagnostic("next_item_staged", gen, c.currentMediaItemIndex)'
        '// R7DIAG_NEXT_CLEARED' = 'diagnostic("next_item_cleared", currentGen, c.currentMediaItemIndex)'
    }
    foreach ($entry in $diagReplacements.GetEnumerator()) {
        if (([regex]::Matches($diagText, [regex]::Escape($entry.Key))).Count -ne 1) { throw "Diagnostic bridge marker missing or repeated: $($entry.Key)" }
        $diagText = $diagText.Replace($entry.Key, $entry.Value)
    }
    [System.IO.File]::WriteAllText($diagBridge, $diagText, [System.Text.UTF8Encoding]::new($false))
    $diagService = Join-Path $mainSrc "kotlin\com\suyashyadav21\whytify\poc\WhytifyMediaService.kt"
    $diagServiceText = Get-Content -LiteralPath $diagService -Raw
    $serviceDumpNeedle = '// R7DIAG_SERVICE_DUMP'
    if (([regex]::Matches($diagServiceText, [regex]::Escape($serviceDumpNeedle))).Count -ne 1) { throw "Diagnostic service marker missing or repeated: $serviceDumpNeedle" }
    $serviceDumpImpl = @'
override fun dump(
        fd: java.io.FileDescriptor?,
        writer: java.io.PrintWriter?,
        args: Array<out String>?
    ) {
        if (writer != null) {
            writer.print(WhytifyAudioBridge.dumpDiagnostics())
            writer.flush()
        }
    }
'@
    $diagServiceText = $diagServiceText.Replace($serviceDumpNeedle, $serviceDumpImpl)
    [System.IO.File]::WriteAllText($diagService, $diagServiceText, [System.Text.UTF8Encoding]::new($false))
    # Wry's normal console logger is disabled in Release. Forward only the exact,
    # numeric diagnostic marker from the generated diagnostic WebChromeClient.
    $chromeHook = @"
override fun onConsoleMessage(consoleMessage: ConsoleMessage): Boolean {
    val diagnosticMessage = consoleMessage.message() ?: ""
    if (diagnosticMessage.matches(Regex("$diagJsRegex")) ||
        diagnosticMessage.matches(Regex("$diagAckRegex"))) {
      com.suyashyadav21.whytify.poc.WhytifyAudioBridge.diagnosticWeb(diagnosticMessage)
      return true
    }
"@
    $chromeText = $chromeText.Replace($chromeNeedle, $chromeHook)
    [System.IO.File]::WriteAllText($diagChrome, $chromeText, [System.Text.UTF8Encoding]::new($false))
}
$proguardSrc = Join-Path $PSScriptRoot "..\android\proguard-rules.pro"
Copy-Item -Path $proguardSrc -Destination $proguardDst -Force
if (Test-Path $rawSrc) {
    $rawDst = Join-Path $mainSrc "res\raw"
    New-Item -ItemType Directory -Force -Path $rawDst | Out-Null
    Copy-Item -Path "$rawSrc\*" -Destination $rawDst -Recurse -Force
}
# C03: Overlay version-controlled Whytify launcher icons, adaptive icon, splash icon, and
# DayNight/API-31+ launch themes onto the generated Gradle project (removing default robot .webp).
$resSrc = Join-Path $PSScriptRoot "..\android\res"
$resDst = Join-Path $mainSrc "res"
Get-ChildItem -Path $resDst -Filter "ic_launcher.webp" -Recurse -ErrorAction SilentlyContinue | Remove-Item -Force
# Remove Dioxus's API 24+ robot foreground vector so drawable/ic_launcher_foreground.xml applies.
$robotFgV24 = Join-Path $resDst "drawable-v24\ic_launcher_foreground.xml"
if (Test-Path $robotFgV24) {
    Remove-Item -LiteralPath $robotFgV24 -Force
    foreach ($sub in @("merged_res", "incremental\$profileDir\merge${profileDir}Resources", "linked_resources_binary_format", "packaged_res", "compiled_local_resources")) {
        $p = Join-Path $appRoot "app\build\intermediates\$sub"
        if (Test-Path $p) { Remove-Item -Recurse -Force $p }
    }
}
Get-ChildItem -Path $resSrc -Directory | Where-Object { $_.Name -ne "raw" } | ForEach-Object {
    $dstDir = Join-Path $resDst $_.Name
    New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
    Copy-Item -Path "$($_.FullName)\*" -Destination $dstDir -Recurse -Force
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
# Disable OS cloud backup and device-to-device data extraction for local-first privacy (Phase 8 L02).
$manifest = [regex]::Replace(
    $manifest,
    '<application\b[^>]*>',
    {
        param($appMatch)
        $appTag = $appMatch.Value
        $appTag = $appTag -replace '\sandroid:allowBackup="[^"]*"', ''
        $appTag = $appTag -replace '\sandroid:fullBackupContent="[^"]*"', ''
        $appTag = $appTag -replace '\sandroid:dataExtractionRules="[^"]*"', ''
        $appTag.Replace(
            '<application',
            '<application android:allowBackup="false" android:fullBackupContent="@xml/backup_rules" android:dataExtractionRules="@xml/data_extraction_rules"'
        )
    }
)
$applicationTags = [regex]::Matches($manifest, '<application\b[^>]*>')
if ($applicationTags.Count -ne 1 -or
    $applicationTags[0].Value -notmatch 'android:allowBackup="false"' -or
    $applicationTags[0].Value -notmatch 'android:fullBackupContent="@xml/backup_rules"' -or
    $applicationTags[0].Value -notmatch 'android:dataExtractionRules="@xml/data_extraction_rules"') {
    throw "Generated Android manifest must disable allowBackup and wire backup/dataExtraction rules."
}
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
    $appStart = -1
    for ($i = 0; $i -lt $manifestTree.Count; $i++) {
        if ($manifestTree[$i] -match '^\s*E: application\b') {
            $appStart = $i
            break
        }
    }
    if ($appStart -lt 0) { throw "Packaged APK $($apk.Name) has no <application> element." }
    $appAttrEnd = $manifestTree.Count
    for ($i = $appStart + 1; $i -lt $manifestTree.Count; $i++) {
        if ($manifestTree[$i] -match '^\s*E: ') {
            $appAttrEnd = $i
            break
        }
    }
    $appAttrs = $manifestTree[$appStart..($appAttrEnd - 1)] -join "`n"
    if ($appAttrs -notmatch 'android:allowBackup.*0x0\b') {
        throw "Packaged APK $($apk.Name) does not set android:allowBackup=false."
    }
    if ($appAttrs -notmatch 'android:fullBackupContent') {
        throw "Packaged APK $($apk.Name) is missing android:fullBackupContent."
    }
    if ($appAttrs -notmatch 'android:dataExtractionRules') {
        throw "Packaged APK $($apk.Name) is missing android:dataExtractionRules."
    }
    Write-Host "Verified packaged allowBackup=false, backup rules, and MainActivity launchMode=singleTask in $($apk.Name)"
}
$apkFiles | Select-Object FullName, @{N="MB";E={[math]::Round($_.Length/1MB, 2)}}
