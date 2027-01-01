package minimal.browser

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import java.util.concurrent.TimeUnit

/** Updates filter lists and synchronises from time to time, also while the app is not in use. */
class Background : JobService() {
    override fun onStartJob(parameters: JobParameters): Boolean {
        val app = application as App
        when (parameters.jobId) {
            // The core knows which lists are due.
            LISTS -> app.updateLists(false) { jobFinished(parameters, false) }
            SYNC -> app.sync.runIfDue { jobFinished(parameters, false) }
        }
        return true
    }

    override fun onStopJob(parameters: JobParameters) = false

    companion object {
        private const val LISTS = 1
        private const val SYNC = 2

        /** To be called when something has changed on which this depends. */
        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            fun periodic(id: Int, hours: Int, network: Int = JobInfo.NETWORK_TYPE_ANY) {
                if (hours == 0) return scheduler.cancel(id)
                val job = JobInfo.Builder(id, ComponentName(context, Background::class.java)).setPeriodic(TimeUnit.HOURS.toMillis(hours.toLong()))
                    .setRequiredNetworkType(network).setRequiresBatteryNotLow(true).build()
                // Scheduling the same again would start the interval anew.
                if (scheduler.getPendingJob(id).let { it == null || it.intervalMillis != job.intervalMillis || it.requiredNetwork != job.requiredNetwork }) scheduler.schedule(job)
            }
            periodic(LISTS, 12)
            val sync = (context.applicationContext as App).sync
            // Folders are on the device.
            periodic(SYNC, sync.checkHours, if (sync.isFolder) JobInfo.NETWORK_TYPE_NONE else JobInfo.NETWORK_TYPE_ANY)
        }
    }
}
