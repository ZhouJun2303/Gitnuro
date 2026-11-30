package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IFetchLfsGitAction
import com.jetpackduba.gitnuro.domain.models.TaskType
import kotlinx.coroutines.Job
import javax.inject.Inject

class FetchLfsUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val fetchLfsGitAction: IFetchLfsGitAction,
) {
    operator fun invoke(): Job =
        useCaseExecutor.executeLaunch(
            taskType = TaskType.LfsFetch,
            dataToRefresh = emptyArray(),
        ) { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            fetchLfsGitAction(worktreePath)
        }
}
