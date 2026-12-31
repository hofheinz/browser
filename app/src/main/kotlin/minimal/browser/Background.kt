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
            SYNC -> {
                if (!app.sync.isOn || app.sync.running) return false
                app.sync.run { jobFinished(parameters, false) }
            }
        }
        return true
    }

    override fun onStopJob(parameters: JobParameters) = false

    companion object {
        private const val LISTS = 1
        private const val SYNC = 2

        fun schedule(context: Context) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            val component = ComponentName(context, Background::class.java)
            fun periodic(id: Int, hours: Long) {
                // Scheduling again would start the interval anew.
                if (scheduler.getPendingJob(id) != null) return
                scheduler.schedule(
                    JobInfo.Builder(id, component).setPeriodic(TimeUnit.HOURS.toMillis(hours))
                        .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setRequiresBatteryNotLow(true).build()
                )
            }
            periodic(LISTS, 12)
            if ((context.applicationContext as App).sync.isOn) periodic(SYNC, 6) else scheduler.cancel(SYNC)
        }
    }
}
