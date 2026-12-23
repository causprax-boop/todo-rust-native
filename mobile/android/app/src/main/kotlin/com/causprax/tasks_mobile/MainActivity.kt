package com.causprax.tasks_mobile

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream

class MainActivity : FlutterActivity() {
    companion object {
        private const val CHANNEL = "com.causprax.tasks/native"
        private const val REQ_PICK_IMAGE = 1001
        private const val REQ_EXPORT_BACKUP = 1002
        private const val REQ_IMPORT_BACKUP = 1003
    }

    private var pendingResult: MethodChannel.Result? = null
    private var pendingTaskId: String = ""
    private var pendingBackupJson: String = ""

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL)
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "getDataDir" -> {
                        if (!filesDir.exists()) filesDir.mkdirs()
                        result.success(filesDir.absolutePath)
                    }
                    "openUrl" -> {
                        val url = call.argument<String>("url") ?: ""
                        try {
                            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
                            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            startActivity(intent)
                            result.success(true)
                        } catch (e: Exception) {
                            result.success(false)
                        }
                    }
                    "openFile" -> {
                        val path = call.argument<String>("path") ?: ""
                        try {
                            val f = File(path)
                            val uri = FileProvider.getUriForFile(
                                this,
                                "$packageName.fileprovider",
                                f
                            )
                            val ext = f.extension.toLowerCase(java.util.Locale.ROOT)
                            val mime = MimeTypeMap.getSingleton()
                                .getMimeTypeFromExtension(ext) ?: "image/*"
                            val intent = Intent(Intent.ACTION_VIEW).apply {
                                setDataAndType(uri, mime)
                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            }
                            startActivity(intent)
                            result.success(true)
                        } catch (e: Exception) {
                            result.success(false)
                        }
                    }
                    "pickImage" -> {
                        if (pendingResult != null) {
                            result.error("BUSY", "Another dialog is open", null)
                            return@setMethodCallHandler
                        }
                        pendingResult = result
                        pendingTaskId = call.argument<String>("taskId") ?: "0"
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                            addCategory(Intent.CATEGORY_OPENABLE)
                            type = "image/*"
                        }
                        startActivityForResult(intent, REQ_PICK_IMAGE)
                    }
                    "exportBackup" -> {
                        if (pendingResult != null) {
                            result.error("BUSY", "Another dialog is open", null)
                            return@setMethodCallHandler
                        }
                        pendingResult = result
                        pendingBackupJson = call.argument<String>("json") ?: "[]"
                        val fileName = call.argument<String>("fileName") ?: "tasks-backup.json"
                        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                            addCategory(Intent.CATEGORY_OPENABLE)
                            type = "application/json"
                            putExtra(Intent.EXTRA_TITLE, fileName)
                        }
                        startActivityForResult(intent, REQ_EXPORT_BACKUP)
                    }
                    "importBackup" -> {
                        if (pendingResult != null) {
                            result.error("BUSY", "Another dialog is open", null)
                            return@setMethodCallHandler
                        }
                        pendingResult = result
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                            addCategory(Intent.CATEGORY_OPENABLE)
                            type = "*/*"
                            putExtra(
                                Intent.EXTRA_MIME_TYPES,
                                arrayOf("application/json", "text/plain")
                            )
                        }
                        startActivityForResult(intent, REQ_IMPORT_BACKUP)
                    }
                    else -> result.notImplemented()
                }
            }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val res = pendingResult ?: return
        pendingResult = null

        if (resultCode != Activity.RESULT_OK || data?.data == null) {
            res.success(null)
            return
        }
        val uri = data.data!!

        when (requestCode) {
            REQ_PICK_IMAGE -> {
                try {
                    val origName = queryDisplayName(uri) ?: "image.png"
                    val ext = origName.substringAfterLast('.', "png").toLowerCase(java.util.Locale.ROOT)
                    val safeExt = if (ext in listOf("png", "jpg", "jpeg", "webp", "gif", "bmp")) ext else "png"
                    val imgId = System.currentTimeMillis().toString()
                    val dir = File(filesDir, "attachments")
                    if (!dir.exists()) dir.mkdirs()
                    val fileName = "${pendingTaskId}-${imgId}.${safeExt}"
                    val dest = File(dir, fileName)
                    contentResolver.openInputStream(uri)?.use { input ->
                        FileOutputStream(dest).use { output ->
                            input.copyTo(output)
                        }
                    }
                    res.success(
                        mapOf(
                            "name" to origName,
                            "file" to fileName,
                            "path" to dest.absolutePath
                        )
                    )
                } catch (e: Exception) {
                    res.error("IO", e.message, null)
                }
            }
            REQ_EXPORT_BACKUP -> {
                try {
                    contentResolver.openOutputStream(uri)?.use { out ->
                        out.write(pendingBackupJson.toByteArray(Charsets.UTF_8))
                    }
                    pendingBackupJson = ""
                    res.success(queryDisplayName(uri) ?: "tasks-backup.json")
                } catch (e: Exception) {
                    pendingBackupJson = ""
                    res.error("IO", e.message, null)
                }
            }
            REQ_IMPORT_BACKUP -> {
                try {
                    val content = contentResolver.openInputStream(uri)?.use {
                        it.readBytes().toString(Charsets.UTF_8)
                    } ?: ""
                    res.success(content)
                } catch (e: Exception) {
                    res.error("IO", e.message, null)
                }
            }
        }
    }

    private fun queryDisplayName(uri: Uri): String? {
        return try {
            contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0 && cursor.moveToFirst()) cursor.getString(idx) else null
            }
        } catch (_: Exception) {
            null
        }
    }
}
