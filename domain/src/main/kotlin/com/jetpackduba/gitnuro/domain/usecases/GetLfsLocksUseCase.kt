package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IGetLfsLocksGitAction
import com.jetpackduba.gitnuro.domain.models.LfsLockInfo
import javax.inject.Inject

class GetLfsLocksUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val getLfsLocksGitAction: IGetLfsLocksGitAction,
) {
    suspend operator fun invoke(): Either<List<LfsLockInfo>, AppError> =
        useCaseExecutor.execute { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            getLfsLocksGitAction(worktreePath)
        }
}
