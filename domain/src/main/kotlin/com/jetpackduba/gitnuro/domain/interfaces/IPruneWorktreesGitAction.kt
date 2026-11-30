package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError

interface IPruneWorktreesGitAction {
    suspend operator fun invoke(worktreePath: String): Either<Unit, GitError>
}
