package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IGetLfsLocksGitAction
import com.jetpackduba.gitnuro.domain.models.LfsLockInfo
import java.io.File
import javax.inject.Inject

class GetLfsLocksGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IGetLfsLocksGitAction {
    override suspend operator fun invoke(worktreePath: String): Either<List<LfsLockInfo>, GitError> {
        val result = gitCliRunner.run(
            command = listOf("git", "lfs", "locks", "--json"),
            workingDir = File(worktreePath),
        )

        return when (result) {
            is Either.Err -> Either.Err(result.error)
            is Either.Ok -> {
                val cliResult = result.value

                if (!cliResult.isSuccess) {
                    Either.Err(lfsCliError(cliResult, "git lfs locks"))
                } else {
                    try {
                        Either.Ok(LfsLocksJsonParser.parse(cliResult.stdout))
                    } catch (e: Exception) {
                        Either.Err(
                            GenericError(
                                "Could not parse the Git LFS lock list: ${e.message}",
                                e,
                            )
                        )
                    }
                }
            }
        }
    }
}
