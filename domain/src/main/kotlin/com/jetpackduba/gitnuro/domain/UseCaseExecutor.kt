package com.jetpackduba.gitnuro.domain

import com.jetpackduba.gitnuro.common.TabScope
import com.jetpackduba.gitnuro.common.printLog
import com.jetpackduba.gitnuro.domain.errors.*
import com.jetpackduba.gitnuro.domain.extensions.runOperationInTabScope
import com.jetpackduba.gitnuro.domain.extensions.runOperationInTabScopeAsync
import com.jetpackduba.gitnuro.domain.models.TaskType
import com.jetpackduba.gitnuro.domain.repositories.FailureSeverity
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import com.jetpackduba.gitnuro.domain.repositories.RepositoryStateRepository
import com.jetpackduba.gitnuro.domain.usecases.DataToRefresh
import com.jetpackduba.gitnuro.domain.usecases.RefreshDataUseCase
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import java.util.concurrent.ConcurrentHashMap
import javax.inject.Inject
import javax.inject.Provider
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.measureTimedValue

private const val TAG = "UseCaseExecutor"

private val FOREGROUND_TASK_LOG_THRESHOLD = 200.milliseconds
private val BACKGROUND_TASK_LOG_THRESHOLD = 2_000.milliseconds

@TabScope
class UseCaseExecutor @Inject constructor(
    private val repositoryDataRepository: RepositoryDataRepository,
    private val repositoryStateRepository: RepositoryStateRepository,
    private val refreshDataUseCase: Provider<RefreshDataUseCase>,
    private val scope: TabCoroutineScope,
) {
    /**
     * Everything started through [executeLaunch] or [executeLaunchAsync] that has not finished yet.
     * It allows the tab to cancel in-flight work when the user requests it (or when the tab closes).
     */
    private val runningTasks: MutableSet<Job> = ConcurrentHashMap.newKeySet<Job>()

    suspend fun <T> execute(
        dataToRefresh: Array<DataToRefresh> = emptyArray(),
        refreshEvenIfFailed: Boolean = false,
        block: suspend EitherContext<AppError>.(String) -> Either<T, AppError>,
    ): Either<T, AppError> {
        return executeTask(
            dataToRefresh = dataToRefresh,
            refreshEvenIfFailed = refreshEvenIfFailed,
            block = block,
        )
    }
    suspend fun executeWithoutResult(
        dataToRefresh: Array<DataToRefresh> = emptyArray(),
        refreshEvenIfFailed: Boolean = false,
        block: suspend EitherContext<AppError>.(String) -> Unit,
    ) {
        executeTask(
            dataToRefresh = dataToRefresh,
            refreshEvenIfFailed = refreshEvenIfFailed,
        ) {
            this@executeTask.block(it)
            Either.Ok(Unit)
        }
    }

    fun executeOnTabScope(
        block: suspend EitherContext<AppError>.(String) -> Unit,
    ) {
        scope.launch {
            executeTask(
                refreshEvenIfFailed = false,
                dataToRefresh = emptyArray(),
                block = {
                    block(it)
                    Either.Ok(Unit)
                }
            )
        }
    }

    fun <T> executeLaunch(
        taskType: TaskType,
        dataToRefresh: Array<DataToRefresh>,
        refreshEvenIfFailed: Boolean = false,
        isForegroundTask: Boolean = true,
        notifySuccess: Boolean = true,
        block: suspend EitherContext<AppError>.(String) -> Either<T, AppError>,
    ): Job {
        val job = repositoryStateRepository.runOperationInTabScope(taskType, scope, isForegroundTask) {
            executeTaskWithErrorHandling(
                taskType,
                dataToRefresh,
                refreshEvenIfFailed,
                isForegroundTask,
                notifySuccess,
                block,
            )
        }

        trackTask(job)

        return job
    }

    fun <T> executeLaunchAsync(
        taskType: TaskType,
        dataToRefresh: Array<DataToRefresh>,
        refreshEvenIfFailed: Boolean = false,
        isForegroundTask: Boolean = true,
        notifySuccess: Boolean = true,
        block: suspend EitherContext<AppError>.(String) -> Either<T, AppError>,
    ): Deferred<Either<T, AppError>> {
        val deferred = repositoryStateRepository.runOperationInTabScopeAsync(taskType, scope, isForegroundTask) {
            executeTaskWithErrorHandling(
                taskType,
                dataToRefresh,
                refreshEvenIfFailed,
                isForegroundTask,
                notifySuccess,
                block,
            )
        }

        trackTask(deferred)

        return deferred
    }

    /**
     * Cancels every task started through [executeLaunch] or [executeLaunchAsync] that is still
     * running. Safe to call from any coroutine: the calling coroutine is never part of the tracked
     * set unless it was returned by one of those methods.
     */
    fun cancelActiveTasks() {
        val tasksToCancel = runningTasks.toList()
        runningTasks.clear()

        if (tasksToCancel.isNotEmpty()) {
            printLog(TAG, "Cancelling ${tasksToCancel.size} active task(s)")
        }

        for (task in tasksToCancel) {
            task.cancel()
        }
    }

    private fun trackTask(job: Job) {
        runningTasks.add(job)
        job.invokeOnCompletion { runningTasks.remove(job) }
    }

    private suspend fun <T> executeTaskWithErrorHandling(
        taskType: TaskType,
        dataToRefresh: Array<DataToRefresh>,
        refreshEvenIfFailed: Boolean = false,
        isForegroundTask: Boolean = true,
        notifySuccess: Boolean = true,
        block: suspend EitherContext<AppError>.(String) -> Either<T, AppError>,
    ): Either<T, AppError> {
        return executeTask(
            dataToRefresh = dataToRefresh,
            refreshEvenIfFailed = refreshEvenIfFailed,
            taskType = taskType,
            isForegroundTask = isForegroundTask,
            block = block,
        ).apply {
            when (this) {
                is Either.Err -> repositoryStateRepository.addCompletedTaskFailed(
                    taskType,
                    this.error,
                    FailureSeverity.HIGH,
                )

                is Either.Ok -> if (notifySuccess) {
                    repositoryStateRepository.addCompletedTaskSuccessfully(taskType)
                }
            }
        }
    }

    private suspend fun <T> executeTask(
        dataToRefresh: Array<DataToRefresh>,
        refreshEvenIfFailed: Boolean,
        taskType: TaskType? = null,
        isForegroundTask: Boolean = false,
        block: suspend EitherContext<AppError>.(String) -> Either<T, AppError>
    ): Either<T, AppError> {
        try {
            val repositoryPath = repositoryDataRepository.repositoryPath ?: return Either.Err(RepositoryPathNotSetError)

            val timedResult = measureTimedValue {
                either { block(repositoryPath) }.apply {
                    if (this is Either.Ok || refreshEvenIfFailed) {
                        if (dataToRefresh.isNotEmpty()) {
                            refreshDataUseCase.get()(*dataToRefresh)
                        }
                    }
                }
            }

            // The task may have been cancelled while running a blocking (non-cooperative) JGit
            // call. Do not treat a cancelled task as completed.
            currentCoroutineContext().ensureActive()

            logTaskIfSlow(timedResult.duration, taskType, isForegroundTask)

            return timedResult.value
        } catch (e: CancellationException) {
            // Keep the cancellation semantics: the task was cancelled (tab closed or user request),
            // so it must not be reported as a failed task.
            throw e
        } catch (e: Exception) {
            return Either.Err(GenericError(e.message.orEmpty(), e))
        }
    }

    private fun logTaskIfSlow(duration: Duration, taskType: TaskType?, isForegroundTask: Boolean) {
        val threshold = if (isForegroundTask) {
            FOREGROUND_TASK_LOG_THRESHOLD
        } else {
            BACKGROUND_TASK_LOG_THRESHOLD
        }

        if (duration > threshold) {
            printLog(
                TAG,
                "Task ${taskType ?: "Unspecified"} took $duration " +
                        "(foreground=$isForegroundTask, threshold=$threshold)"
            )
        }
    }
}