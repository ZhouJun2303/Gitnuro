package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.interfaces.IGetCommitFullMessageGitAction
import javax.inject.Inject

/**
 * Loads the full message of a commit on demand. Log commits only carry their subject, so this is
 * used by the views that need the body (commit details, amend and interactive rebase).
 */
class GetCommitFullMessageUseCase @Inject constructor(
    private val getCommitFullMessageGitAction: IGetCommitFullMessageGitAction,
    private val useCaseExecutor: UseCaseExecutor,
) {
    suspend operator fun invoke(commitHash: String): Either<String, AppError> =
        useCaseExecutor.execute { repositoryPath ->
            getCommitFullMessageGitAction(repositoryPath, commitHash)
        }
}
