package com.jetpackduba.gitnuro.data.git.worktree

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.data.git.cli.toCommandResult
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IAddWorktreeGitAction
import java.io.File
import javax.inject.Inject

class AddWorktreeGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IAddWorktreeGitAction {
    override suspend operator fun invoke(
        worktreePath: String,
        newWorktreePath: String,
        branchName: String?,
    ): Either<Unit, GitError> {
        val trimmedPath = newWorktreePath.trim()

        if (trimmedPath.isEmpty()) {
            return Either.Err(GenericError("The worktree path cannot be empty"))
        }

        val target = if (File(trimmedPath).isAbsolute) {
            File(trimmedPath)
        } else {
            File(worktreePath, trimmedPath)
        }

        if (target.exists()) {
            if (!target.isDirectory) {
                return Either.Err(
                    GenericError("The path '$trimmedPath' already exists and is not a directory")
                )
            }

            if (target.list()?.isNotEmpty() == true) {
                return Either.Err(
                    GenericError("The directory '$trimmedPath' is not empty")
                )
            }
        }

        val command = buildList {
            add("git")
            add("worktree")
            add("add")

            branchName?.trim()?.takeIf { it.isNotEmpty() }?.let { branch ->
                add("-b")
                add(branch)
            }

            // Passed as its own argument on purpose: paths with spaces must not be quoted
            add(trimmedPath)
        }

        return gitCliRunner.run(
            command = command,
            workingDir = File(worktreePath),
        ).toCommandResult("git worktree add")
    }
}
