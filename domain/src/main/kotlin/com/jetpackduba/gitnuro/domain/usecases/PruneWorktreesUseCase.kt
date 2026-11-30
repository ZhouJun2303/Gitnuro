package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IPruneWorktreesGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class PruneWorktreesUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val pruneWorktreesGitAction: IPruneWorktreesGitAction,
) {
    operator fun invoke(): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.PruneWorktrees,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            pruneWorktreesGitAction(worktreePath)
        }
}
