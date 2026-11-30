package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IUnlockLfsFileGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class UnlockLfsFileUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val unlockLfsFileGitAction: IUnlockLfsFileGitAction,
) {
    operator fun invoke(filePath: String, force: Boolean = false): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.UnlockLfsFile,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            unlockLfsFileGitAction(worktreePath, filePath, force)
        }
}
