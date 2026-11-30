package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError

interface IUnlockLfsFileGitAction {
    suspend operator fun invoke(
        worktreePath: String,
        filePath: String,
        force: Boolean,
    ): Either<Unit, GitError>
}
