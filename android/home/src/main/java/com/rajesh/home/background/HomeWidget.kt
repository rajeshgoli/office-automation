package com.rajesh.home.background

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.view.View
import android.widget.RemoteViews
import androidx.compose.ui.graphics.toArgb
import com.rajesh.home.MainActivity
import com.rajesh.home.R
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.TempUnit
import com.rajesh.home.ui.HomeColors
import com.rajesh.home.ui.roomTemp
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** What the widget shows, already in this phone's units and room names. */
@Serializable
data class WidgetModel(val door: String, val doorColor: Int, val rooms: List<WidgetRoom>)

@Serializable
data class WidgetRoom(val name: String, val temp: String, val color: Int)

object HomeWidget {
    private const val PREFS = "home_widget"
    private const val KEY_MODEL = "model"
    private const val MAX_ROOMS = 6
    private val json = Json { ignoreUnknownKeys = true }

    private val roomIds = listOf(
        Triple(R.id.room0, R.id.room0_name, R.id.room0_temp),
        Triple(R.id.room1, R.id.room1_name, R.id.room1_temp),
        Triple(R.id.room2, R.id.room2_name, R.id.room2_temp),
        Triple(R.id.room3, R.id.room3_name, R.id.room3_temp),
        Triple(R.id.room4, R.id.room4_name, R.id.room4_temp),
        Triple(R.id.room5, R.id.room5_name, R.id.room5_temp),
    )

    fun model(snapshot: HouseSnapshot, unit: TempUnit, names: Map<String, String>): WidgetModel {
        val lock = snapshot.lock
        val (door, doorColor) = when (lock?.locked) {
            true -> "Front door locked" to HomeColors.Locked
            false -> "Front door unlocked" to HomeColors.Unlocked
            null -> (if (lock == null) "" else "Front door ?") to HomeColors.Secondary
        }
        val rooms = snapshot.zones.take(MAX_ROOMS).map { zone ->
            val color = when (zone.activity) {
                "heating" -> HomeColors.Heat
                "cooling" -> HomeColors.Cool
                else -> HomeColors.Label
            }
            WidgetRoom(
                name = names[zone.serial] ?: zone.name,
                temp = roomTemp(zone.temperatureC, unit),
                color = color.toArgb(),
            )
        }
        return WidgetModel(door, doorColor.toArgb(), rooms)
    }

    /** Saves [model] and redraws every Home widget with it. */
    fun publish(context: Context, model: WidgetModel) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_MODEL, json.encodeToString(WidgetModel.serializer(), model))
            .apply()
        val manager = AppWidgetManager.getInstance(context)
        val ids = manager.getAppWidgetIds(ComponentName(context, HomeWidgetProvider::class.java))
        if (ids.isNotEmpty()) render(context, manager, ids, model)
    }

    fun renderSaved(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val saved = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_MODEL, null)
        val model = saved?.let { runCatching { json.decodeFromString(WidgetModel.serializer(), it) }.getOrNull() }
        render(context, manager, ids, model)
    }

    private fun render(context: Context, manager: AppWidgetManager, ids: IntArray, model: WidgetModel?) {
        val views = RemoteViews(context.packageName, R.layout.widget_home)
        val open = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        views.setOnClickPendingIntent(R.id.widget_root, open)
        if (model != null) {
            views.setTextViewText(R.id.widget_door, model.door)
            views.setTextColor(R.id.widget_door, model.doorColor)
        }
        roomIds.forEachIndexed { index, (cell, name, temp) ->
            val room = model?.rooms?.getOrNull(index)
            if (room == null) {
                views.setViewVisibility(cell, if (model == null) View.VISIBLE else View.INVISIBLE)
            } else {
                views.setViewVisibility(cell, View.VISIBLE)
                views.setTextViewText(name, room.name)
                views.setTextViewText(temp, room.temp)
                views.setTextColor(temp, room.color)
            }
        }
        manager.updateAppWidget(ids, views)
    }
}

class HomeWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        HomeWidget.renderSaved(context, manager, ids)
        HomeSyncWorker.syncNow(context)
    }
}
