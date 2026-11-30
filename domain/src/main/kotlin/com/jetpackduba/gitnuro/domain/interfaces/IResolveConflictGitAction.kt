package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.models.ConflictResolution

interface IResolveConflictGitAction {
    suspend operator fun invoke(
        repositoryPath: String,
        filePath: String,
        resolution: ConflictResolution,
    ): Either<Unit, GitError>
}
