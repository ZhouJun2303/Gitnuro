package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IPruneLfsGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class PruneLfsUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val pruneLfsGitAction: IPruneLfsGitAction,
) {
    operator fun invoke(): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.LfsPrune,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            pruneLfsGitAction(worktreePath)
        }
}
