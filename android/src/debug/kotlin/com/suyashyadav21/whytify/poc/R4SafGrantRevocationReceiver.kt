package com.suyashyadav21.whytify.poc

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.DocumentsContract
import android.util.Log

/**
 * Debug-build-only R4 acceptance helper. It can release exactly one freshly
 * selected test tree whose unique directory and complete contents match the
 * generated fixture set. It is not reachable through the production JNI bridge.
 */
class R4SafGrantRevocationReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (!BuildConfig.DEBUG || intent.action != ACTION_RELEASE_TEST_GRANT) {
            setResultCode(Activity.RESULT_CANCELED)
            setResultData("not_available")
            return
        }

        try {
            val treeName = requireNotNull(intent.getStringExtra(EXTRA_TREE_NAME))
            require(TREE_NAME.matches(treeName)) { "invalid_test_tree_name" }
            val expectedFiles = requireNotNull(intent.getStringArrayListExtra(EXTRA_FILES))
                .toSet()
            require(expectedFiles.isNotEmpty()) { "missing_expected_files" }
            require(expectedFiles.all(FILE_NAME::matches)) { "invalid_expected_file" }

            val expectedDocumentId = "primary:Music/$treeName"
            val resolver = context.contentResolver
            val matchingGrants = resolver.persistedUriPermissions.filter { grant ->
                grant.isReadPermission &&
                    DocumentsContract.isTreeUri(grant.uri) &&
                    runCatching { DocumentsContract.getTreeDocumentId(grant.uri) }
                        .getOrNull() == expectedDocumentId
            }
            require(matchingGrants.size == 1) { "test_tree_grant_not_unique" }

            val grant = matchingGrants.single()
            val uri = grant.uri
            val savedTrees = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getStringSet(TREE_URIS, emptySet())
                .orEmpty()
            require(uri.toString() in savedTrees) { "test_tree_not_selected_in_app" }

            val actualFiles = readDirectFiles(context, uri, expectedDocumentId)
            require(actualFiles == expectedFiles) { "test_tree_contents_mismatch" }

            resolver.releasePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
            val remains = resolver.persistedUriPermissions.any {
                it.uri == uri && it.isReadPermission
            }
            check(!remains) { "test_tree_grant_still_present" }

            setResultCode(Activity.RESULT_OK)
            setResultData("released")
            Log.i(TAG, "R4 test-only SAF grant released tree=$treeName files=${actualFiles.size}")
        } catch (failure: Exception) {
            setResultCode(Activity.RESULT_CANCELED)
            setResultData(failure.message ?: failure.javaClass.simpleName)
            Log.e(TAG, "R4 test-only SAF grant release rejected: ${failure.javaClass.simpleName}")
        }
    }

    private fun readDirectFiles(
        context: Context,
        treeUri: android.net.Uri,
        documentId: String,
    ): Set<String> {
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, documentId)
        val names = mutableSetOf<String>()
        context.contentResolver.query(
            childrenUri,
            arrayOf(
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
            ),
            null,
            null,
            null,
        )?.use { cursor ->
            val nameColumn = cursor.getColumnIndexOrThrow(
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            )
            val mimeColumn = cursor.getColumnIndexOrThrow(
                DocumentsContract.Document.COLUMN_MIME_TYPE,
            )
            while (cursor.moveToNext()) {
                val name = cursor.getString(nameColumn) ?: error("missing_test_file_name")
                val mime = cursor.getString(mimeColumn)
                require(mime != DocumentsContract.Document.MIME_TYPE_DIR) {
                    "unexpected_directory_in_test_tree"
                }
                require(FILE_NAME.matches(name)) { "unexpected_file_in_test_tree" }
                require(names.add(name)) { "duplicate_file_in_test_tree" }
            }
        } ?: error("test_tree_unreadable")
        return names
    }

    private companion object {
        const val ACTION_RELEASE_TEST_GRANT =
            "com.suyashyadav21.whytify.poc.action.R4_RELEASE_TEST_SAF_GRANT"
        const val EXTRA_TREE_NAME = "tree_name"
        const val EXTRA_FILES = "expected_files"
        const val PREFS = "whytify-local-library"
        const val TREE_URIS = "selected-trees"
        const val TAG = "WhytifyR4SafTest"
        val TREE_NAME = Regex("WhytifyR4_Acceptance_[A-Za-z0-9_]{8,64}")
        val FILE_NAME = Regex("WhytifyR4_[A-Za-z0-9_]+\\.(aac|flac|m4a|ogg|opus|wav)")
    }
}
