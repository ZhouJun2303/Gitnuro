package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IListWorktreesGitAction
import com.jetpackduba.gitnuro.domain.models.WorktreeInfo
import javax.inject.Inject

/**
 * Lists every worktree registered in the current repository. The Git CLI is run from the worktree
 * directory (not from the `.git` directory) because `git worktree` expects a working tree as its
 * context.
 */
class ListWorktreesUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getWorktreeUseCase: GetWorktreeUseCase,
    private val listWorktreesGitAction: IListWorktreesGitAction,
) {
    suspend operator fun invoke(): Either<List<WorktreeInfo>, AppError> =
        useCaseExecutor.execute { _ ->
            val worktreePath = getWorktreeUseCase().bind()

            listWorktreesGitAction(worktreePath)
        }
}
