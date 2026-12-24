package com.causprax.tasks_mobile

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.widget.RemoteViews

class TasksWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray
    ) {
        for (appWidgetId in appWidgetIds) {
            updateOne(context, appWidgetManager, appWidgetId)
        }
    }

    companion object {
        private const val PREFS = "tasks_widget_prefs"

        fun saveAndRefresh(context: Context, active: Int, overdue: Int, topTask: String) {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                .putInt("active", active)
                .putInt("overdue", overdue)
                .putString("topTask", topTask)
                .apply()

            val mgr = AppWidgetManager.getInstance(context)
            val ids = mgr.getAppWidgetIds(ComponentName(context, TasksWidgetProvider::class.java))
            for (id in ids) {
                updateOne(context, mgr, id)
            }
        }

        private fun updateOne(context: Context, mgr: AppWidgetManager, id: Int) {
            val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val active = prefs.getInt("active", 0)
            val overdue = prefs.getInt("overdue", 0)
            val top = prefs.getString("topTask", "Tap to open Tasks") ?: "Tap to open Tasks"

            val countText = when {
                active == 0 -> "All done!"
                overdue > 0 -> "$overdue hurry · $active undone"
                else -> "$active undone"
            }

            val launch = Intent(context, MainActivity::class.java)
            val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            } else {
                PendingIntent.FLAG_UPDATE_CURRENT
            }
            val pi = PendingIntent.getActivity(context, 0, launch, flags)

            val views = RemoteViews(context.packageName, R.layout.tasks_widget).apply {
                setTextViewText(R.id.widget_count, countText)
                setTextViewText(R.id.widget_top_task, top)
                setOnClickPendingIntent(R.id.widget_root, pi)
            }
            mgr.updateAppWidget(id, views)
        }
    }
}
