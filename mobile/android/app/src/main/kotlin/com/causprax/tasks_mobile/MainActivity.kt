package com.causprax.tasks_mobile

import android.app.Activity
import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.util.Locale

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
    private var pendingSharedPayload: Map<String, String>? = null
    private var channelRef: MethodChannel? = null

    override fun onCreate(savedInstanceState: android.os.Bundle?) {
        super.onCreate(savedInstanceState)
        captureSharedIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        captureSharedIntent(intent)
        pendingSharedPayload?.let { payload ->
            channelRef?.invokeMethod("onSharedContent", payload)
            pendingSharedPayload = null
        }
    }

    private fun captureSharedIntent(intent: Intent?) {
        if (intent == null || intent.action != Intent.ACTION_SEND) return
        val type = intent.type ?: return
        if (type.startsWith("text/")) {
            val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT) ?: return
            if (sharedText.trim().isNotEmpty()) {
                pendingSharedPayload = mapOf("kind" to "text", "value" to sharedText.trim())
            }
        } else if (type.startsWith("image/")) {
            val uri = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM) ?: return
            try {
                val origName = queryDisplayName(uri) ?: "shared.png"
                val ext = origName.substringAfterLast('.', "png").toLowerCase(Locale.ROOT)
                val safeExt = if (ext in listOf("png", "jpg", "jpeg", "webp", "gif", "bmp")) ext else "png"
                val dir = File(filesDir, "attachments")
                if (!dir.exists()) dir.mkdirs()
                val fileName = "shared-${System.currentTimeMillis()}.$safeExt"
                val dest = File(dir, fileName)
                contentResolver.openInputStream(uri)?.use { input ->
                    FileOutputStream(dest).use { output -> input.copyTo(output) }
                }
                pendingSharedPayload = mapOf(
                    "kind" to "image",
                    "name" to origName,
                    "file" to fileName
                )
            } catch (_: Exception) {
            }
        }
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val ch = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL)
        channelRef = ch
        ch.setMethodCallHandler { call, result ->
            when (call.method) {
                "getDataDir" -> {
                    if (!filesDir.exists()) filesDir.mkdirs()
                    result.success(filesDir.absolutePath)
                }
                "consumeSharedContent" -> {
                    val p = pendingSharedPayload
                    pendingSharedPayload = null
                    result.success(p)
                }
                "scheduleReminder" -> {
                    val idStr = call.argument<String>("id") ?: "0"
                    val title = call.argument<String>("title") ?: "Task Due!"
                    val body = call.argument<String>("body") ?: ""
                    val triggerMs = (call.argument<Number>("triggerMs") ?: 0).toLong()
                    scheduleAlarm(idStr.hashCode(), title, body, triggerMs)
                    result.success(true)
                }
                "cancelReminder" -> {
                    val idStr = call.argument<String>("id") ?: "0"
                    cancelAlarm(idStr.hashCode())
                    result.success(true)
                }
                "updateWidget" -> {
                    val active = call.argument<Int>("active") ?: 0
                    val overdue = call.argument<Int>("overdue") ?: 0
                    val topTask = call.argument<String>("topTask") ?: "Tap to open Tasks"
                    TasksWidgetProvider.saveAndRefresh(this, active, overdue, topTask)
                    result.success(true)
                }
                "openUrl" -> {
                    val url = (call.argument<String>("url") ?: "").trim()
                    try {
                        val parsed = Uri.parse(url)
                        val scheme = parsed.scheme?.toLowerCase(Locale.ROOT) ?: ""
                        if (scheme != "https" && scheme != "http") {
                            result.success(false)
                            return@setMethodCallHandler
                        }
                        val intent = Intent(Intent.ACTION_VIEW, parsed)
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
                        val attDir = File(filesDir, "attachments").canonicalPath + File.separator
                        val f = File(path).canonicalFile
                        if (!f.path.startsWith(attDir)) {
                            result.success(false)
                            return@setMethodCallHandler
                        }
                        val uri = FileProvider.getUriForFile(
                            this,
                            "$packageName.fileprovider",
                            f
                        )
                        val ext = f.extension.toLowerCase(Locale.ROOT)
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

    private fun scheduleAlarm(notifId: Int, title: String, body: String, triggerMs: Long) {
        if (triggerMs <= System.currentTimeMillis()) return
        val am = getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val intent = Intent(this, NotificationReceiver::class.java).apply {
            putExtra("notifId", notifId)
            putExtra("title", title)
            putExtra("body", body)
        }
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        } else {
            PendingIntent.FLAG_UPDATE_CURRENT
        }
        val pi = PendingIntent.getBroadcast(this, notifId, intent, flags)
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerMs, pi)
            } else {
                am.set(AlarmManager.RTC_WAKEUP, triggerMs, pi)
            }
        } catch (_: Exception) {
        }
    }

    private fun cancelAlarm(notifId: Int) {
        val am = getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val intent = Intent(this, NotificationReceiver::class.java)
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE
        } else {
            PendingIntent.FLAG_NO_CREATE
        }
        val pi = PendingIntent.getBroadcast(this, notifId, intent, flags)
        if (pi != null) {
            am.cancel(pi)
            pi.cancel()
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
                    val ext = origName.substringAfterLast('.', "png").toLowerCase(Locale.ROOT)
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
                if (idx >= 0 && cursor.moveToFirst()) {
                    cursor.getString(idx)?.substringAfterLast('/')?.substringAfterLast('\\')
                } else null
            }
        } catch (_: Exception) {
            null
        }
    }
}
