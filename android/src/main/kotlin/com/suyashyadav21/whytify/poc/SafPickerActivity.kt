package com.suyashyadav21.whytify.poc

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.core.content.ContextCompat

/** Small picker host. User-granted content URIs stay URIs all the way to Media3. */
class SafPickerActivity : Activity() {
    companion object {
        const val EXTRA_ACTION = "whytify.local.action"
        const val EXTRA_REQUEST_ID = "whytify.local.request_id"
        const val EXTRA_BACKUP_PATH = "whytify.backup.path"
        const val EXTRA_BACKUP_FILENAME = "whytify.backup.filename"
        private const val ACTION_PLAY = "play"
        private const val ACTION_FILES = "files"
        private const val ACTION_FOLDER = "folder"
        private const val ACTION_SCAN = "scan"
        private const val ACTION_EXPORT_BACKUP = "backup_export"
        private const val ACTION_IMPORT_BACKUP = "backup_import"
        private const val MAX_BACKUP_BYTES = 64L * 1024L * 1024L
        private const val REQ_PICK = 4101
        private const val REQ_MEDIA_PERMISSION = 4102
        private const val STATE_ACTION = "whytify.local.state.action"
        private const val STATE_REQUEST_ID = "whytify.local.state.request_id"
        private const val STATE_BACKUP_PATH = "whytify.backup.state.path"
        private const val STATE_BACKUP_FILENAME = "whytify.backup.state.filename"
        private const val STATE_PICKER_PENDING = "whytify.local.state.picker_pending"
        private const val STATE_PERMISSION_PENDING = "whytify.local.state.permission_pending"
        private const val STATE_HANDLED = "whytify.local.state.handled"
    }

    private var requestId = 0L
    private var action = ACTION_PLAY
    private var backupPath: String? = null
    private var backupFilename: String = "whytify-backup.json"
    private var pickerPending = false
    private var permissionPending = false
    private var resultHandled = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        action = savedInstanceState?.getString(STATE_ACTION)
            ?: intent.getStringExtra(EXTRA_ACTION)
            ?: ACTION_PLAY
        requestId = savedInstanceState?.getLong(STATE_REQUEST_ID)
            ?: intent.getLongExtra(EXTRA_REQUEST_ID, 0L)
        backupPath = savedInstanceState?.getString(STATE_BACKUP_PATH)
            ?: intent.getStringExtra(EXTRA_BACKUP_PATH)
        backupFilename = savedInstanceState?.getString(STATE_BACKUP_FILENAME)
            ?: intent.getStringExtra(EXTRA_BACKUP_FILENAME)
            ?: "whytify-backup.json"
        pickerPending = savedInstanceState?.getBoolean(STATE_PICKER_PENDING) ?: false
        permissionPending = savedInstanceState?.getBoolean(STATE_PERMISSION_PENDING) ?: false
        resultHandled = savedInstanceState?.getBoolean(STATE_HANDLED) ?: false
        if (savedInstanceState != null) {
            if (resultHandled) finish()
            // Android restores the child picker/permission request. Relaunching here would create
            // a second native operation and could leave a stale Rust scan request behind.
            if (pickerPending || permissionPending || resultHandled) return
        }
        when (action) {
            ACTION_FILES -> openFiles()
            ACTION_FOLDER -> openFolder()
            ACTION_SCAN -> beginScan()
            ACTION_EXPORT_BACKUP -> openBackupSave()
            ACTION_IMPORT_BACKUP -> openBackupLoad()
            else -> openPlaybackFile()
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString(STATE_ACTION, action)
        outState.putLong(STATE_REQUEST_ID, requestId)
        outState.putString(STATE_BACKUP_PATH, backupPath)
        outState.putString(STATE_BACKUP_FILENAME, backupFilename)
        outState.putBoolean(STATE_PICKER_PENDING, pickerPending)
        outState.putBoolean(STATE_PERMISSION_PENDING, permissionPending)
        outState.putBoolean(STATE_HANDLED, resultHandled)
        super.onSaveInstanceState(outState)
    }

    private fun openPlaybackFile() {
        launchPicker(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "audio/*"
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        })
    }

    private fun openFiles() {
        launchPicker(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "audio/*"
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        })
    }

    private fun openFolder() {
        launchPicker(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        })
    }

    private fun openBackupSave() {
        launchPicker(Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
            putExtra(Intent.EXTRA_TITLE, backupFilename)
        })
    }

    private fun openBackupLoad() {
        launchPicker(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
            putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("application/json", "text/plain", "*/*"))
        })
    }

    private fun launchPicker(picker: Intent) {
        pickerPending = true
        try {
            startActivityForResult(picker, REQ_PICK)
        } catch (_: Exception) {
            pickerPending = false
            report(emptyList(), complete = true, error = "picker_unavailable")
            finish()
        }
    }

    private fun beginScan() {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.READ_MEDIA_AUDIO) != PackageManager.PERMISSION_GRANTED
        ) {
            permissionPending = true
            try {
                requestPermissions(arrayOf(Manifest.permission.READ_MEDIA_AUDIO), REQ_MEDIA_PERMISSION)
            } catch (_: Exception) {
                permissionPending = false
                report(emptyList(), complete = true, error = "permission_request_failed")
                finish()
            }
        } else {
            LocalLibraryScanner.scanSavedSources(applicationContext, requestId, mediaStoreAllowed = Build.VERSION.SDK_INT >= 33)
            finish()
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQ_MEDIA_PERMISSION || resultHandled) return
        resultHandled = true
        permissionPending = false
        val granted = grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED
        LocalLibraryScanner.scanSavedSources(
            applicationContext,
            requestId,
            mediaStoreAllowed = granted,
            permissionDenied = !granted,
        )
        finish()
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != REQ_PICK || resultHandled) return
        resultHandled = true
        pickerPending = false
        if (resultCode != RESULT_OK || data == null) {
            if (action == ACTION_EXPORT_BACKUP || action == ACTION_IMPORT_BACKUP) {
                WhytifyAudioBridge.onBackupResult(requestId, action, "", "cancelled")
            } else {
                report(emptyList(), complete = true)
            }
            finish()
            return
        }
        try {
            when (action) {
                ACTION_EXPORT_BACKUP -> handleBackupExport(data.data)
                ACTION_IMPORT_BACKUP -> handleBackupImport(data.data)
                ACTION_FOLDER -> {
                    val uri = data.data
                    if (uri == null) {
                        report(emptyList(), complete = true)
                    } else {
                        val persisted = persistGrant(uri, data.flags)
                        if (persisted) {
                            LocalLibraryScanner.rememberTree(this, uri)
                        }
                        LocalLibraryScanner.scanSelectedTree(applicationContext, requestId, uri)
                    }
                }
                ACTION_FILES -> {
                    val uris = selectedUris(data)
                    uris.forEach { uri ->
                        if (persistGrant(uri, data.flags)) {
                            LocalLibraryScanner.rememberFile(this, uri)
                        }
                    }
                    LocalLibraryScanner.scanSelectedFiles(applicationContext, requestId, uris)
                }
                else -> {
                    val uri: Uri? = data.data
                    if (uri != null) {
                        persistGrant(uri, data.flags)
                        val name = LocalLibraryScanner.displayName(this, uri) ?: "Selected Audio"
                        WhytifyAudioBridge.onSafPicked(uri.toString(), name)
                    }
                }
            }
        } catch (_: Exception) {
            report(emptyList(), complete = true, error = "scan_failed")
        } finally {
            finish()
        }
    }

    private fun selectedUris(data: Intent): List<Uri> {
        val values = linkedSetOf<Uri>()
        data.data?.let(values::add)
        data.clipData?.let { clips ->
            for (i in 0 until clips.itemCount) clips.getItemAt(i).uri?.let(values::add)
        }
        return values.toList()
    }

    private fun persistGrant(uri: Uri, returnedFlags: Int): Boolean {
        val flags = returnedFlags and Intent.FLAG_GRANT_READ_URI_PERMISSION
        if (flags == 0) {
            return false
        }
        return try {
            contentResolver.takePersistableUriPermission(uri, flags)
            true
        } catch (_: SecurityException) {
            // Keep the current session usable without recording a non-durable source reference.
            false
        }
    }

    override fun onResume() {
        super.onResume()
    }

    override fun onPause() {
        super.onPause()
    }

    override fun onStop() {
        super.onStop()
    }

    override fun onDestroy() {
        if ((pickerPending || permissionPending) && !isChangingConfigurations && !resultHandled) {
            resultHandled = true
            pickerPending = false
            permissionPending = false
            if (action == ACTION_EXPORT_BACKUP || action == ACTION_IMPORT_BACKUP) {
                WhytifyAudioBridge.onBackupResult(requestId, action, "", "cancelled")
            } else {
                report(emptyList(), complete = true)
            }
        }
        super.onDestroy()
    }

    private fun handleBackupExport(uri: Uri?) {
        val srcPath = backupPath
        if (uri == null || srcPath.isNullOrEmpty()) {
            WhytifyAudioBridge.onBackupResult(requestId, ACTION_EXPORT_BACKUP, "", "io_error")
            return
        }
        val req = requestId
        Thread {
            val src = java.io.File(srcPath)
            try {
                if (!src.isFile || src.length() > MAX_BACKUP_BYTES) {
                    WhytifyAudioBridge.onBackupResult(req, ACTION_EXPORT_BACKUP, "", "too_large")
                    return@Thread
                }
                val out = contentResolver.openOutputStream(uri, "wt")
                    ?: run {
                        WhytifyAudioBridge.onBackupResult(req, ACTION_EXPORT_BACKUP, "", "io_error")
                        return@Thread
                    }
                out.use { dst ->
                    java.io.FileInputStream(src).use { input ->
                        input.copyTo(dst, bufferSize = 64 * 1024)
                    }
                    dst.flush()
                }
                WhytifyAudioBridge.onBackupResult(req, ACTION_EXPORT_BACKUP, "", "")
            } catch (_: Exception) {
                WhytifyAudioBridge.onBackupResult(req, ACTION_EXPORT_BACKUP, "", "io_error")
            } finally {
                src.delete()
            }
        }.start()
    }

    private fun handleBackupImport(uri: Uri?) {
        if (uri == null) {
            WhytifyAudioBridge.onBackupResult(requestId, ACTION_IMPORT_BACKUP, "", "io_error")
            return
        }
        val req = requestId
        val outFile = java.io.File(cacheDir, "whytify-import-$req.json")
        Thread {
            try {
                val input = contentResolver.openInputStream(uri)
                    ?: run {
                        WhytifyAudioBridge.onBackupResult(req, ACTION_IMPORT_BACKUP, "", "io_error")
                        return@Thread
                    }
                var total = 0L
                val buf = ByteArray(64 * 1024)
                input.use { src ->
                    java.io.FileOutputStream(outFile).use { dst ->
                        while (true) {
                            val n = src.read(buf)
                            if (n <= 0) break
                            total += n
                            if (total > MAX_BACKUP_BYTES) {
                                dst.close()
                                outFile.delete()
                                WhytifyAudioBridge.onBackupResult(req, ACTION_IMPORT_BACKUP, "", "too_large")
                                return@Thread
                            }
                            dst.write(buf, 0, n)
                        }
                        dst.flush()
                    }
                }
                WhytifyAudioBridge.onBackupResult(req, ACTION_IMPORT_BACKUP, outFile.absolutePath, "")
            } catch (_: Exception) {
                outFile.delete()
                WhytifyAudioBridge.onBackupResult(req, ACTION_IMPORT_BACKUP, "", "io_error")
            }
        }.start()
    }

    private fun report(
        items: List<org.json.JSONObject>,
        complete: Boolean,
        error: String? = null,
    ) {
        LocalLibraryScanner.emitPayload(requestId, items, complete, error = error)
    }
}
