package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.AppStateManager
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.okOrNull
import com.jetpackduba.gitnuro.domain.interfaces.ICloseRepositoryGitAction
import com.jetpackduba.gitnuro.domain.interfaces.IOpenRepositoryGitAction
import com.jetpackduba.gitnuro.domain.interfaces.IRetainRepositoryGitAction
import com.jetpackduba.gitnuro.domain.models.RepositorySelectionState
import com.jetpackduba.gitnuro.domain.models.TaskType
import com.jetpackduba.gitnuro.domain.repositories.FailureSeverity
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import com.jetpackduba.gitnuro.domain.repositories.RepositoryStateRepository
import javax.inject.Inject

class OpenRepositoryUseCase @Inject constructor(
    private val repositoryDataRepository: RepositoryDataRepository,
    private val repositoryStateRepository: RepositoryStateRepository,
    private val openRepositoryGitAction: IOpenRepositoryGitAction,
    private val refreshDataUseCase: RefreshDataUseCase,
    private val observeRepositoryToRefreshUseCase: ObserveRepositoryToRefreshUseCase,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val appStateManager: AppStateManager,
    private val retainRepositoryGitAction: IRetainRepositoryGitAction,
    private val closeRepositoryGitAction: ICloseRepositoryGitAction,
) {
    suspend operator fun invoke(directory: String) {
        val previousRepositoryPath = repositoryDataRepository.repositoryPath
        val repositoryPathResult = openRepositoryGitAction(directory)

        when (repositoryPathResult) {
            is Either.Err ->  {
                if (previousRepositoryPath != null) {
                    closeRepositoryGitAction(previousRepositoryPath)
                }

                repositoryDataRepository.setRepositorySelectionState(RepositorySelectionState.None)
                repositoryStateRepository.addCompletedTaskFailed(
                    TaskType.RepositoryOpen,
                    repositoryPathResult.error,
                    FailureSeverity.HIGH,
                )
            }
            is Either.Ok -> {
                val newRepositoryPath = repositoryPathResult.value

                if (previousRepositoryPath != null && previousRepositoryPath != newRepositoryPath) {
                    closeRepositoryGitAction(previousRepositoryPath)
                }

                if (previousRepositoryPath != newRepositoryPath) {
                    retainRepositoryGitAction(newRepositoryPath)
                }

                repositoryDataRepository.setRepositorySelectionState(RepositorySelectionState.Open(newRepositoryPath))

                val worktree = getWorktreeUseCase().okOrNull()
                if (worktree != null) {
                    appStateManager.repositoryTabChanged(worktree)
                }

                refreshDataUseCase(DataToRefresh.ALL)
                observeRepositoryToRefreshUseCase()
            }
        }
    }
}