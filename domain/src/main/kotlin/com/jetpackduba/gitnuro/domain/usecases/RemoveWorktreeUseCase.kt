package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IRemoveWorktreeGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class RemoveWorktreeUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val removeWorktreeGitAction: IRemoveWorktreeGitAction,
) {
    operator fun invoke(worktreeToRemovePath: String, force: Boolean = false): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.RemoveWorktree,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            removeWorktreeGitAction(worktreePath, worktreeToRemovePath, force)
        }
}
