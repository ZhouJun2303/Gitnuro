package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError

interface IAddWorktreeGitAction {
    suspend operator fun invoke(
        worktreePath: String,
        newWorktreePath: String,
        branchName: String?,
    ): Either<Unit, GitError>
}
