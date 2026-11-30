package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError

interface IRemoveWorktreeGitAction {
    suspend operator fun invoke(
        worktreePath: String,
        worktreeToRemovePath: String,
        force: Boolean,
    ): Either<Unit, GitError>
}
