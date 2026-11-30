package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IAddWorktreeGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class AddWorktreeUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val addWorktreeGitAction: IAddWorktreeGitAction,
) {
    operator fun invoke(newWorktreePath: String, branchName: String? = null): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.AddWorktree,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            addWorktreeGitAction(worktreePath, newWorktreePath, branchName)
        }
}
