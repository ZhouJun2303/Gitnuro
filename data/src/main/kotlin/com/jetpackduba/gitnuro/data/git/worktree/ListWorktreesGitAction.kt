package com.jetpackduba.gitnuro.data.git.worktree

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IListWorktreesGitAction
import com.jetpackduba.gitnuro.domain.models.WorktreeInfo
import java.io.File
import javax.inject.Inject

class ListWorktreesGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IListWorktreesGitAction {
    override suspend operator fun invoke(worktreePath: String): Either<List<WorktreeInfo>, GitError> {
        val result = gitCliRunner.run(
            command = listOf("git", "worktree", "list", "--porcelain"),
            workingDir = File(worktreePath),
        )

        return when (result) {
            is Either.Err -> Either.Err(result.error)
            is Either.Ok -> {
                val cliResult = result.value

                if (cliResult.isSuccess) {
                    Either.Ok(WorktreePorcelainParser.parse(cliResult.stdout))
                } else {
                    Either.Err(GenericError(cliResult.failureMessage("git worktree list")))
                }
            }
        }
    }
}
