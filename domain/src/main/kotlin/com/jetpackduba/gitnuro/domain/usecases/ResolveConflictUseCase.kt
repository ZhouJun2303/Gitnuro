package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.interfaces.IResolveConflictGitAction
import com.jetpackduba.gitnuro.domain.models.ConflictResolution
import com.jetpackduba.gitnuro.domain.models.TaskType
import javax.inject.Inject

class ResolveConflictUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val resolveConflictGitAction: IResolveConflictGitAction,
) {
    operator fun invoke(filePath: String, resolution: ConflictResolution) {
        useCaseExecutor.executeLaunch(
            taskType = TaskType.ResolveConflict,
            dataToRefresh = arrayOf(DataToRefresh.STATUS),
        ) { repositoryPath ->
            resolveConflictGitAction(repositoryPath, filePath, resolution)
        }
    }
}
