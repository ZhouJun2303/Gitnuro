package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.models.LfsLockInfo

interface IGetLfsLocksGitAction {
    suspend operator fun invoke(worktreePath: String): Either<List<LfsLockInfo>, GitError>
}
