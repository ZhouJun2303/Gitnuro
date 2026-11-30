package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.ILockLfsFileGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class LockLfsFileUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val lockLfsFileGitAction: ILockLfsFileGitAction,
) {
    operator fun invoke(filePath: String): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.LockLfsFile,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            lockLfsFileGitAction(worktreePath, filePath)
        }
}
