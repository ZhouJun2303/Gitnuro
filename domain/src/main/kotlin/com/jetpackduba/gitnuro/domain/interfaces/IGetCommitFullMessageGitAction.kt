package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError

interface IGetCommitFullMessageGitAction {
    suspend operator fun invoke(repositoryPath: String, commitHash: String): Either<String, GitError>
}
