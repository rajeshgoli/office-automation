package com.rajesh.home.background

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import com.rajesh.home.data.HomePreferences
import com.rajesh.home.data.HouseRepository
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.NotifyCategory
import com.rajesh.oa.core.data.SettingsRepository
import kotlinx.coroutines.flow.first
import java.util.concurrent.TimeUnit

/**
 * What a fresh snapshot means for this phone outside the app's screen: the
 * widget redraws and new alerts become notifications.
 */
object HomeSync {
    /**
     * [inApp] is true when the app's screen fetched the snapshot: hearts then
     * rain on screen instead of becoming a notification.
     */
    suspend fun handle(context: Context, snapshot: HouseSnapshot, inApp: Boolean) {
        val prefs = HomePreferences(context)
        val names = prefs.roomNames.first()
        HomeWidget.publish(context, HomeWidget.model(snapshot, prefs.unit.first(), names))

        val notifier = HomeNotifier(context)
        notifier.ensureChannels()
        val fresh = prefs.takeNewAlerts(snapshot.alerts)
        val off = prefs.notifyOff.first()
        val renames = snapshot.zones.mapNotNull { zone -> names[zone.serial]?.let { zone.name to it } }.toMap()
        fresh
            .filter { alert -> NotifyCategory.forKind(alert.kind)?.let { it !in off } == true }
            .forEach { notifier.postAlert(it, renames) }

        if (!inApp && prefs.takeHeartsToNotify(snapshot.hearts, System.currentTimeMillis() / 1000.0)) {
            notifier.postHearts()
        }
    }
}

/**
 * Every 15 minutes or so, even with the app closed: widget and notifications.
 * A framework JobService, so no WorkManager dependency.
 */
class HomeSyncWorker : JobService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onStartJob(params: JobParameters): Boolean {
        scope.launch {
            try {
                sync(applicationContext)
            } finally {
                jobFinished(params, false)
            }
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean = true

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "HomeSync"
        private const val PERIODIC_JOB = 4701
        private const val NOW_JOB = 4702

        private suspend fun sync(context: Context) {
            val settings = SettingsRepository(context)
            if (!settings.isAuthenticated.first()) return
            val snapshot = runCatching { HouseRepository(settings).snapshot() }
                .onFailure { Log.w(TAG, "background refresh failed", it) }
                .getOrNull()
                ?: return
            HomeSync.handle(context, snapshot, inApp = false)
        }

        private fun job(context: Context, id: Int) =
            JobInfo.Builder(id, ComponentName(context, HomeSyncWorker::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)

        /** Schedules the periodic sync unless it is already scheduled. */
        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java) ?: return
            if (scheduler.getPendingJob(PERIODIC_JOB) != null) return
            // Never let background scheduling take the app down.
            runCatching {
                scheduler.schedule(
                    job(context, PERIODIC_JOB)
                        .setPeriodic(TimeUnit.MINUTES.toMillis(15))
                        .setPersisted(true)
                        .build(),
                )
            }.onFailure { Log.w(TAG, "couldn't schedule the background sync", it) }
        }

        fun syncNow(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java) ?: return
            runCatching { scheduler.schedule(job(context, NOW_JOB).build()) }
                .onFailure { Log.w(TAG, "couldn't start a sync", it) }
        }
    }
}
