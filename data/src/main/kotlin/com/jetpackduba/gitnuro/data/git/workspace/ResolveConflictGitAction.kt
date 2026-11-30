package com.jetpackduba.gitnuro.data.git.workspace

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IResolveConflictGitAction
import com.jetpackduba.gitnuro.domain.models.ConflictResolution
import org.eclipse.jgit.api.CheckoutCommand
import org.eclipse.jgit.api.Git
import org.eclipse.jgit.dircache.DirCacheEntry
import javax.inject.Inject

/**
 * Resolves a conflicting file by picking one side (ours/theirs) or by deleting it, mirroring
 * `git checkout-index --stage=N` followed by `git add`, and `git rm` for deletions.
 */
class ResolveConflictGitAction @Inject constructor(
    private val jgit: JGit,
) : IResolveConflictGitAction {
    override suspend fun invoke(
        repositoryPath: String,
        filePath: String,
        resolution: ConflictResolution,
    ): Either<Unit, GitError> = jgit.provide(repositoryPath) { git ->
        when (resolution) {
            ConflictResolution.OURS -> checkoutStage(
                git = git,
                filePath = filePath,
                stageNumber = DirCacheEntry.STAGE_2,
                checkoutStage = CheckoutCommand.Stage.OURS,
            )

            ConflictResolution.THEIRS -> checkoutStage(
                git = git,
                filePath = filePath,
                stageNumber = DirCacheEntry.STAGE_3,
                checkoutStage = CheckoutCommand.Stage.THEIRS,
            )

            ConflictResolution.DELETE -> deleteFile(git, filePath)
        }
    }

    private fun checkoutStage(
        git: Git,
        filePath: String,
        stageNumber: Int,
        checkoutStage: CheckoutCommand.Stage,
    ) {
        val stages = stagesOf(git, filePath)
        val isUnmerged = stages.any { it > DirCacheEntry.STAGE_0 }

        // In a modify/delete conflict the selected side has no stage in the index because it
        // deleted the file. Resolving in its favour is equivalent to `git rm`, otherwise JGit
        // would silently leave the working tree untouched and `git add` would stage the
        // conflict markers.
        if (isUnmerged && stageNumber !in stages) {
            deleteFile(git, filePath)
            return
        }

        git
            .checkout()
            .setStage(checkoutStage)
            .addPath(filePath)
            .call()

        git
            .add()
            .addFilepattern(filePath)
            .call()
    }

    private fun deleteFile(git: Git, filePath: String) {
        git
            .rm()
            .addFilepattern(filePath)
            .call()
    }

    /**
     * Returns all index stages that exist for [filePath]. An empty set means the path is not
     * in the index, while a set containing stage 0 means the path is not unmerged.
     */
    private fun stagesOf(git: Git, filePath: String): Set<Int> {
        val dirCache = git.repository.readDirCache()
        val stages = mutableSetOf<Int>()
        var position = dirCache.findEntry(filePath)

        if (position < 0) {
            return stages
        }

        while (position < dirCache.entryCount) {
            val entry = dirCache.getEntry(position)

            if (entry.pathString != filePath) {
                break
            }

            stages.add(entry.stage)
            position++
        }

        return stages
    }
}
