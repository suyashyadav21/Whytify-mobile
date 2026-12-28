package com.suyashyadav21.whytify.poc

import android.content.ContentResolver
import android.content.Context
import android.database.Cursor
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Base64
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.ArrayDeque
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

/** All provider queries and tag reads happen off the UI and playback threads. */
object LocalLibraryScanner {
    private const val TAG = "WhytifyLocalScan"
    private const val PREFS = "whytify-local-library"
    private const val FILE_URIS = "selected-files"
    private const val TREE_URIS = "selected-trees"
    private const val CACHE_URIS = "metadata-cache-uris"
    private const val MAX_TRACKS = 5_000
    private const val MAX_TREE_DEPTH = 12
    private const val MAX_TREE_DOCUMENTS = 50_000
    private const val BATCH_SIZE = 8
    private const val MAX_EMBEDDED_ART_BYTES = 16 * 1024 * 1024
    private const val MAX_ARTWORK_BASE64_CHARS = 96 * 1024
    private const val METADATA_CACHE_FLUSH_SIZE = 128
    private val AUDIO_EXTENSIONS = setOf("mp3", "flac", "wav", "aac", "m4a", "ogg", "opus")
    private val activeScanRequest = AtomicLong(0L)
    private val scanMetadataCache = ThreadLocal<MetadataCache>()

    private data class Item(
        val uri: String,
        val sourceGroup: String,
        val displayName: String,
        val title: String?,
        val artist: String?,
        val album: String?,
        val durationMs: Long,
        val genre: String?,
        val trackNumber: String?,
        val year: Int?,
        val folder: String?,
        val sizeBytes: Long,
        val modifiedMs: Long,
        val source: String,
        val artwork: String?,
        val locationKey: String?,
    ) {
        fun json() = JSONObject().apply {
            put("uri", uri)
            put("source_group", sourceGroup)
            put("display_name", displayName)
            putOpt("title", title)
            putOpt("artist", artist)
            putOpt("album", album)
            put("duration_ms", durationMs.coerceAtLeast(0L))
            putOpt("genre", genre)
            putOpt("track_number", trackNumber)
            putOpt("year", year)
            putOpt("folder", folder)
            put("size_bytes", sizeBytes.coerceAtLeast(0L))
            put("modified_ms", modifiedMs.coerceAtLeast(0L))
            put("source", source)
            putOpt("location_key", locationKey)
            putOpt("artwork_base64", artwork)
        }
    }

    /** Canonical identity shared by external-storage SAF document IDs and MediaStore rows. */
    private fun externalStorageLocationKey(documentId: String?): String? {
        if (documentId.isNullOrBlank()) return null
        val separator = documentId.indexOf(':')
        if (separator <= 0 || separator == documentId.lastIndex) return null
        val volume = documentId.substring(0, separator).trim().lowercase()
        val path = documentId.substring(separator + 1).trim('/')
        if (volume.isBlank() || path.isBlank()) return null
        return "external:$volume:$path"
    }

    private fun externalStorageDocumentKey(uri: Uri): String? {
        if (uri.authority != "com.android.externalstorage.documents") return null
        return runCatching {
            externalStorageLocationKey(DocumentsContract.getDocumentId(uri))
        }.getOrNull()
    }

    private fun mediaStoreLocationKey(
        volumeName: String?,
        relativePath: String?,
        displayName: String?,
    ): String? {
        val rawVolume = volumeName?.trim()?.lowercase()?.takeIf {
            it.isNotBlank() && it != "internal"
        } ?: return null
        val volume = if (rawVolume == "external_primary") "primary" else rawVolume
        val name = displayName?.trim()?.trim('/')?.takeIf { it.isNotBlank() } ?: return null
        val path = listOf(relativePath?.trim()?.trim('/'), name)
            .filter { !it.isNullOrBlank() }
            .joinToString("/")
        return externalStorageLocationKey("$volume:$path")
    }

    private val prefsLock = Any()

    fun rememberFile(context: Context, uri: Uri) = remember(context, FILE_URIS, uri)
    fun rememberTree(context: Context, uri: Uri) = remember(context, TREE_URIS, uri)

    private fun remember(context: Context, key: String, uri: Uri): Boolean = synchronized(prefsLock) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val values = prefs.getStringSet(key, emptySet()).orEmpty().toMutableSet()
        values += uri.toString()
        prefs.edit().putStringSet(key, values).commit()
    }

    fun displayName(context: Context, uri: Uri): String? = try {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }
    } catch (_: Exception) {
        null
    }

    fun scanSelectedFiles(context: Context, requestId: Long, uris: List<Uri>) {
        runScan(context, requestId) { output ->
            var error: String? = if (uris.size > MAX_TRACKS) "scan_limit" else null
            for (uri in uris.take(MAX_TRACKS)) {
                val item = readDocument(context, uri, "saf_file", null, cacheKey(uri.toString()))
                if (item == null) error = "access_revoked" else output.add(item)
            }
            ScanResult(emptyList(), false, error)
        }
    }

    fun scanSelectedTree(context: Context, requestId: Long, treeUri: Uri) {
        runScan(context, requestId) { output ->
            val complete = scanTree(context, treeUri, cacheKey(treeUri.toString()), output)
            ScanResult(emptyList(), false, if (complete) null else "scan_limit")
        }
    }

    fun scanSavedSources(
        context: Context,
        requestId: Long,
        mediaStoreAllowed: Boolean,
        permissionDenied: Boolean = false,
    ) {
        runScan(context, requestId) { output ->
            val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val reconcile = mutableListOf<String>()
            var scanError: String? = null
            prefs.getStringSet(FILE_URIS, emptySet()).orEmpty().forEach { raw ->
                if (output.count < MAX_TRACKS) {
                    val uri = runCatching { Uri.parse(raw) }.getOrNull()
                    if (uri != null) {
                        val group = cacheKey(raw)
                        reconcile += group
                        try {
                            val item = readDocument(context, uri, "saf_file", null, group)
                            if (item == null) scanError = "access_revoked" else output.add(item)
                        } catch (_: Exception) {
                            scanError = "access_revoked"
                        }
                    }
                } else scanError = "scan_limit"
            }
            prefs.getStringSet(TREE_URIS, emptySet()).orEmpty().forEach { raw ->
                if (output.count < MAX_TRACKS) {
                    val uri = runCatching { Uri.parse(raw) }.getOrNull()
                    if (uri != null) {
                        val group = cacheKey(raw)
                        try {
                            val complete = scanTree(context, uri, group, output)
                            if (complete) reconcile += group
                            else scanError = "scan_limit"
                        } catch (_: SecurityException) {
                            // A revoked tree grant marks only this tree's former entries missing.
                            reconcile += group
                            scanError = "access_revoked"
                        } catch (_: Exception) {
                            scanError = "scan_failed"
                        }
                    }
                } else scanError = "scan_limit"
            }
            if (mediaStoreAllowed && Build.VERSION.SDK_INT >= 33 && output.count < MAX_TRACKS) {
                try {
                    when (scanMediaStore(context, output)) {
                        true -> reconcile += "media_store"
                        false -> scanError = "scan_limit"
                        null -> scanError = "scan_failed"
                    }
                } catch (_: SecurityException) {
                    scanError = "access_revoked"
                } catch (_: Exception) {
                    scanError = "scan_failed"
                }
            }
            ScanResult(reconcile, permissionDenied, scanError)
        }
    }

    private data class ScanResult(
        val reconcileGroups: List<String>,
        val permissionDenied: Boolean,
        val error: String?,
    )

    /** Streams bounded item batches to Rust while retaining only URI identities for deduplication. */
    private class ScanOutput(private val requestId: Long) {
        private val seenUris = HashSet<String>()
        private val seenLocations = HashSet<String>()
        private val batch = ArrayList<Item>(BATCH_SIZE)
        private val locationAliases = ArrayList<JSONObject>(BATCH_SIZE)
        private var finished = false
        var count: Int = 0
            private set

        fun add(item: Item) {
            if (count >= MAX_TRACKS || !seenUris.add(item.uri)) return
            val locationKey = item.locationKey
            if (locationKey != null && !seenLocations.add(locationKey)) {
                locationAliases += JSONObject()
                    .put("uri", item.uri)
                    .put("location_key", locationKey)
                if (locationAliases.size >= BATCH_SIZE) emit(complete = false)
                return
            }
            batch += item
            count++
            if (batch.size >= BATCH_SIZE || locationAliases.size >= BATCH_SIZE) {
                emit(complete = false)
            }
        }

        @Synchronized
        fun finish(result: ScanResult) {
            if (finished) return
            emit(
                complete = true,
                reconcileGroups = result.reconcileGroups,
                permissionDenied = result.permissionDenied,
                error = result.error,
            )
            finished = true
        }

        private fun emit(
            complete: Boolean,
            reconcileGroups: List<String> = emptyList(),
            permissionDenied: Boolean = false,
            error: String? = null,
        ) {
            val payload = JSONObject().apply {
                put("items", JSONArray().also { array -> batch.forEach { array.put(it.json()) } })
                put("location_aliases", JSONArray().also { array ->
                    locationAliases.forEach { array.put(it) }
                })
                put("complete", complete)
                put("permission_denied", permissionDenied)
                if (complete) put("reconcile_groups", JSONArray(reconcileGroups))
                error?.let { put("error", it) }
            }
            WhytifyAudioBridge.nativeOnLocalLibraryResult(requestId, payload.toString())
            batch.clear()
            locationAliases.clear()
        }
    }

    private fun runScan(
        context: Context,
        requestId: Long,
        work: (ScanOutput) -> ScanResult,
    ) {
        if (!activeScanRequest.compareAndSet(0L, requestId)) {
            emitPayload(requestId, emptyList(), complete = true, error = "scan_busy")
            return
        }
        try {
            thread(name = "whytify-local-scan", isDaemon = true) {
                val output = ScanOutput(requestId)
                var metadataCache: MetadataCache? = null
                try {
                    metadataCache = MetadataCache(context)
                    scanMetadataCache.set(metadataCache)
                    val result = try {
                        work(output)
                    } catch (_: SecurityException) {
                        ScanResult(emptyList(), false, "access_revoked")
                    } catch (_: Exception) {
                        ScanResult(emptyList(), false, "scan_failed")
                    }
                    output.finish(result)
                } catch (failure: Exception) {
                    Log.e(TAG, "scan failed request=$requestId", failure)
                    runCatching { output.finish(ScanResult(emptyList(), false, "scan_failed")) }
                        .onFailure { Log.e(TAG, "completion callback failed request=$requestId", it) }
                } finally {
                    runCatching { metadataCache?.flush() }
                    scanMetadataCache.remove()
                    activeScanRequest.compareAndSet(requestId, 0L)
                }
            }
        } catch (failure: Exception) {
            activeScanRequest.compareAndSet(requestId, 0L)
            Log.e(TAG, "scan thread could not start request=$requestId", failure)
            emitPayload(requestId, emptyList(), complete = true, error = "scan_failed")
        }
    }

    /** Avoid rewriting a growing SharedPreferences file once for every row in a large scan. */
    private class MetadataCache(context: Context) {
        private val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        private val keys = prefs.getStringSet(CACHE_URIS, emptySet()).orEmpty().toMutableSet()
        private val pending = linkedMapOf<String, String>()
        private val removed = mutableListOf<String>()

        fun get(key: String): JSONObject? =
            (pending[key] ?: prefs.getString("meta:$key", null))
                ?.let { runCatching { JSONObject(it) }.getOrNull() }

        fun put(key: String, value: JSONObject) {
            keys += key
            pending[key] = value.toString()
            if (keys.size > MAX_TRACKS) {
                val stale = keys.firstOrNull { it != key }
                if (stale != null) {
                    keys.remove(stale)
                    pending.remove(stale)
                    removed += stale
                }
            }
            if (pending.size >= METADATA_CACHE_FLUSH_SIZE) flush()
        }

        fun flush() {
            if (pending.isEmpty() && removed.isEmpty()) return
            val editor = prefs.edit().putStringSet(CACHE_URIS, keys.toSet())
            pending.forEach { (key, json) -> editor.putString("meta:$key", json) }
            removed.forEach { key -> editor.remove("meta:$key") }
            editor.apply()
            pending.clear()
            removed.clear()
        }
    }

    private fun scanMediaStore(context: Context, output: ScanOutput): Boolean? {
        val resolver = context.contentResolver
        val projection = mutableListOf(
            MediaStore.Audio.Media._ID,
            MediaStore.Audio.Media.DISPLAY_NAME,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.DURATION,
            MediaStore.Audio.Media.SIZE,
            MediaStore.Audio.Media.DATE_MODIFIED,
            MediaStore.Audio.Media.TRACK,
            MediaStore.Audio.Media.YEAR,
        )
        if (Build.VERSION.SDK_INT >= 29) {
            projection += MediaStore.MediaColumns.RELATIVE_PATH
            projection += MediaStore.MediaColumns.VOLUME_NAME
        }
        val collection = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
        val cursor = resolver.query(
            collection,
            projection.toTypedArray(),
            "${MediaStore.Audio.Media.IS_MUSIC} != 0 AND ${MediaStore.Audio.Media.DURATION} > 0",
            null,
            "${MediaStore.Audio.Media.TITLE} COLLATE NOCASE ASC",
        ) ?: return null
        var complete = true
        cursor.use {
            val idCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media._ID)
            val nameCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.DISPLAY_NAME)
            val titleCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.TITLE)
            val artistCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.ARTIST)
            val albumCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM)
            val durationCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.DURATION)
            val sizeCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.SIZE)
            val modifiedCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.DATE_MODIFIED)
            val trackCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.TRACK)
            val yearCol = it.getColumnIndexOrThrow(MediaStore.Audio.Media.YEAR)
            val folderCol = it.getColumnIndex("relative_path")
            val volumeCol = it.getColumnIndex(MediaStore.MediaColumns.VOLUME_NAME)
            while (it.moveToNext()) {
                if (output.count >= MAX_TRACKS) {
                    complete = false
                    break
                }
                val mediaId = it.getLong(idCol)
                val uri = Uri.withAppendedPath(collection, mediaId.toString())
                val displayName = it.stringOrNull(nameCol) ?: "Audio"
                val relativePath = it.stringOrNull(folderCol)
                val volumeName = if (volumeCol >= 0) it.stringOrNull(volumeCol) else null
                val locationKey = mediaStoreLocationKey(volumeName, relativePath, displayName)
                val row = JSONObject().apply {
                    putOpt("title", it.stringOrNull(titleCol))
                    putOpt("artist", it.stringOrNull(artistCol))
                    putOpt("album", it.stringOrNull(albumCol))
                    put("duration_ms", it.getLong(durationCol).coerceAtLeast(0L))
                    putOpt("track_number", it.stringOrNull(trackCol))
                    putOpt("year", it.nullableInt(yearCol))
                }
                readItem(
                    context, uri, displayName, "media_store", "media_store",
                    relativePath?.trimEnd('/'), it.getLong(sizeCol),
                    it.getLong(modifiedCol) * 1000L, row, locationKey,
                )?.let(output::add)
            }
        }
        return complete
    }

    private fun scanTree(context: Context, treeUri: Uri, group: String, output: ScanOutput): Boolean {
        if (!DocumentsContract.isTreeUri(treeUri)) return false
        val resolver = context.contentResolver
        val rootId = DocumentsContract.getTreeDocumentId(treeUri)
        val pending = ArrayDeque<Pair<String, Pair<Int, String>>>()
        pending.add(rootId to (0 to ""))
        val visited = HashSet<String>()
        visited.add(rootId)
        var visitedCount = 1
        var complete = true
        while (pending.isNotEmpty() && output.count < MAX_TRACKS) {
            val (documentId, info) = pending.removeFirst()
            val (depth, relativeFolder) = info
            val children = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, documentId)
            val cursor = resolver.query(
                children,
                arrayOf(
                    DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                    DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                    DocumentsContract.Document.COLUMN_MIME_TYPE,
                    DocumentsContract.Document.COLUMN_SIZE,
                    DocumentsContract.Document.COLUMN_LAST_MODIFIED,
                ),
                null,
                null,
                null,
            )
            if (cursor == null) {
                complete = false
                continue
            }
            cursor.use {
                val idCol = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameCol = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val mimeCol = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
                val sizeCol = it.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
                val timeCol = it.getColumnIndex(DocumentsContract.Document.COLUMN_LAST_MODIFIED)
                while (it.moveToNext()) {
                    if (output.count >= MAX_TRACKS) {
                        complete = false
                        break
                    }
                    val childId = it.getString(idCol) ?: continue
                    if (!visited.add(childId)) continue
                    visitedCount++
                    if (visitedCount > MAX_TREE_DOCUMENTS) {
                        complete = false
                        pending.clear()
                        break
                    }
                    val name = it.getString(nameCol) ?: "Audio"
                    val mime = it.getString(mimeCol).orEmpty()
                    val childFolder = listOf(relativeFolder, name).filter { s -> s.isNotBlank() }.joinToString("/")
                    if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                        if (depth < MAX_TREE_DEPTH) pending.add(childId to (depth + 1 to childFolder))
                        else complete = false
                    } else if (isAudio(name, mime)) {
                        val uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, childId)
                        val size = if (sizeCol >= 0 && !it.isNull(sizeCol)) it.getLong(sizeCol) else 0L
                        val modified = if (timeCol >= 0 && !it.isNull(timeCol)) it.getLong(timeCol) else 0L
                        try {
                            readItem(
                                context,
                                uri,
                                name,
                                "saf_folder",
                                group,
                                relativeFolder.ifBlank { null },
                                size,
                                modified,
                                null,
                            )?.let(output::add)
                        } catch (_: Exception) {
                            // Keep the tree scan incomplete so a bad or inaccessible item cannot
                            // make otherwise indexed tracks look deleted.
                            complete = false
                        }
                    }
                }
            }
        }
        if (pending.isNotEmpty()) complete = false
        return complete
    }

    private fun readDocument(context: Context, uri: Uri, source: String, folder: String?, group: String): Item? {
        return try {
            val name = displayName(context, uri) ?: return null
            val info = context.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) c.getLong(0) else 0L
            } ?: 0L
            val modified = runCatching { context.contentResolver.query(
                uri,
                arrayOf(DocumentsContract.Document.COLUMN_LAST_MODIFIED),
                null,
                null,
                null,
            )?.use { cursor ->
                if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getLong(0) else 0L
            } ?: 0L }.getOrDefault(0L)
            readItem(context, uri, name, source, group, folder, info, modified, null)
        } catch (_: Exception) {
            null
        }
    }

    private fun readItem(
        context: Context,
        uri: Uri,
        name: String,
        source: String,
        sourceGroup: String,
        folder: String?,
        size: Long,
        modifiedMs: Long,
        rowMetadata: JSONObject?,
        locationKey: String? = externalStorageDocumentKey(uri),
    ): Item? {
        if (uri.toString().length > 16_384) return null
        if (!isAudio(name, context.contentResolver.getType(uri).orEmpty())) return null
        val key = cacheKey(uri.toString())
        val stamp = "$size:$modifiedMs"
        val metadataCache = scanMetadataCache.get() ?: MetadataCache(context)
        val cached = metadataCache.get(key)
        val unchanged = modifiedMs > 0L && cached?.optString("stamp") == stamp
        val metadata = if (unchanged) {
            cached ?: JSONObject()
        } else {
            readMetadata(context, uri, rowMetadata)
        }
        val title = metadata.optStringOrNull("title") ?: rowMetadata?.optStringOrNull("title")
        val artist = metadata.optStringOrNull("artist") ?: rowMetadata?.optStringOrNull("artist")
        val album = metadata.optStringOrNull("album") ?: rowMetadata?.optStringOrNull("album")
        val duration = metadata.optLong("duration_ms", rowMetadata?.optLong("duration_ms", 0L) ?: 0L)
        val genre = metadata.optStringOrNull("genre")
        val track = metadata.optStringOrNull("track_number") ?: rowMetadata?.optStringOrNull("track_number")
        val year = metadata.optIntOrNull("year") ?: rowMetadata?.optIntOrNull("year")
        val artwork = if (unchanged) null else metadata.optStringOrNull("artwork_base64")
        if (!unchanged) {
            val cachedMetadata = JSONObject().apply {
                put("stamp", stamp)
                putOpt("title", title)
                putOpt("artist", artist)
                putOpt("album", album)
                put("duration_ms", duration.coerceAtLeast(0L))
                putOpt("genre", genre)
                putOpt("track_number", track)
                putOpt("year", year)
            }
            metadataCache.put(key, cachedMetadata)
        }
        return Item(
            uri = uri.toString(),
            sourceGroup = sourceGroup,
            displayName = name.take(1024),
            title = title?.take(2048),
            artist = artist?.take(2048),
            album = album?.take(2048),
            durationMs = duration,
            genre = genre?.take(2048),
            trackNumber = track?.take(128),
            year = year,
            folder = folder?.take(2048),
            sizeBytes = size,
            modifiedMs = modifiedMs,
            source = source,
            artwork = artwork,
            locationKey = locationKey,
        )
    }

    private fun readMetadata(context: Context, uri: Uri, row: JSONObject?): JSONObject {
        val metadata = JSONObject(row?.toString() ?: "{}")
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, uri)
            fun get(key: Int) = retriever.extractMetadata(key)?.trim()?.takeIf { it.isNotEmpty() }?.take(2048)
            get(MediaMetadataRetriever.METADATA_KEY_TITLE)?.let { metadata.put("title", it) }
            get(MediaMetadataRetriever.METADATA_KEY_ARTIST)?.let { metadata.put("artist", it) }
            get(MediaMetadataRetriever.METADATA_KEY_ALBUM)?.let { metadata.put("album", it) }
            get(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()?.let { metadata.put("duration_ms", it) }
            get(MediaMetadataRetriever.METADATA_KEY_GENRE)?.let { metadata.put("genre", it) }
            get(MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER)?.let { metadata.put("track_number", it) }
            get(MediaMetadataRetriever.METADATA_KEY_YEAR)?.toIntOrNull()?.let { metadata.put("year", it) }
            runCatching { retriever.embeddedPicture }
                .getOrNull()
                ?.takeIf { it.size <= MAX_EMBEDDED_ART_BYTES }
                ?.let { bytes ->
                compactArtwork(bytes)?.let { metadata.put("artwork_base64", it) }
            }
        } catch (_: Exception) {
            // MediaStore metadata and filename fallback remain usable when a decoder/tag reader fails.
        } finally {
            runCatching { retriever.release() }
        }
        return metadata
    }

    private fun compactArtwork(encoded: String?): String? {
        if (encoded.isNullOrBlank() || encoded.length > 6 * 1024 * 1024) return null
        val bytes = runCatching { Base64.decode(encoded, Base64.DEFAULT) }.getOrNull() ?: return null
        return compactArtwork(bytes)
    }

    private fun compactArtwork(bytes: ByteArray): String? {
        if (bytes.isEmpty() || bytes.size > MAX_EMBEDDED_ART_BYTES) return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0 || bounds.outWidth > 8192 || bounds.outHeight > 8192) return null
        var sample = 1
        while (bounds.outWidth / sample > 640 || bounds.outHeight / sample > 640) sample *= 2
        val opts = BitmapFactory.Options().apply { inSampleSize = sample }
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return null
        val bitmap = if (decoded.width > 320 || decoded.height > 320) {
            val scale = minOf(320f / decoded.width, 320f / decoded.height)
            Bitmap.createScaledBitmap(decoded, (decoded.width * scale).toInt().coerceAtLeast(1), (decoded.height * scale).toInt().coerceAtLeast(1), true)
                .also { if (it !== decoded) decoded.recycle() }
        } else decoded
        var outputBitmap = bitmap
        return try {
            ByteArrayOutputStream().use { out ->
                var quality = 82
                var encodedArtwork: String? = null
                while (encodedArtwork == null) {
                    out.reset()
                    if (!outputBitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)) return null
                    val encoded = out.toByteArray()
                    val base64Chars = ((encoded.size + 2) / 3) * 4
                    if (base64Chars <= MAX_ARTWORK_BASE64_CHARS) {
                        encodedArtwork = Base64.encodeToString(encoded, Base64.NO_WRAP)
                    } else {
                        if (outputBitmap.width <= 64 && outputBitmap.height <= 64) return null
                        val width = (outputBitmap.width / 2).coerceAtLeast(1)
                        val height = (outputBitmap.height / 2).coerceAtLeast(1)
                        val smaller = Bitmap.createScaledBitmap(outputBitmap, width, height, true)
                        if (outputBitmap !== bitmap) outputBitmap.recycle()
                        outputBitmap = smaller
                        quality = (quality - 8).coerceAtLeast(48)
                    }
                }
                encodedArtwork
            }
        } finally {
            if (outputBitmap !== bitmap) outputBitmap.recycle()
            bitmap.recycle()
        }
    }

    private fun isAudio(name: String, mime: String): Boolean {
        if (mime.startsWith("audio/", ignoreCase = true)) return true
        val ext = name.substringAfterLast('.', "").lowercase()
        return ext in AUDIO_EXTENSIONS
    }

    private fun cacheKey(value: String): String = MessageDigest.getInstance("SHA-256")
        .digest(value.toByteArray(Charsets.UTF_8))
        .take(16)
        .joinToString("") { "%02x".format(it.toInt() and 0xff) }

    private fun Cursor.stringOrNull(index: Int): String? =
        if (index < 0 || isNull(index)) null else getString(index)?.trim()?.takeIf { it.isNotEmpty() }?.take(2048)

    private fun Cursor.nullableInt(index: Int): Int? =
        if (index < 0 || isNull(index)) null else getInt(index).takeIf { it > 0 }

    private fun JSONObject.optStringOrNull(key: String): String? =
        optString(key).trim().takeIf { it.isNotEmpty() && it != "null" }

    private fun JSONObject.optIntOrNull(key: String): Int? =
        if (!has(key) || isNull(key)) null else optInt(key).takeIf { it > 0 }

    fun emitPayload(
        requestId: Long,
        items: List<JSONObject>,
        complete: Boolean,
        error: String? = null,
    ) {
        val payload = JSONObject().apply {
            put("items", JSONArray(items))
            put("complete", complete)
            error?.let { put("error", it) }
        }
        WhytifyAudioBridge.nativeOnLocalLibraryResult(requestId, payload.toString())
    }
}
