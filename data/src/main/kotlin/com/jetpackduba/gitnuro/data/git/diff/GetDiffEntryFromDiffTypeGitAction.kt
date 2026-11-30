package com.jetpackduba.gitnuro.data.git.diff

import com.jetpackduba.gitnuro.domain.models.DiffType
import org.eclipse.jgit.api.Git
import org.eclipse.jgit.diff.DiffEntry
import javax.inject.Inject

interface IGetDiffEntryFromDiffTypeGitAction {
    suspend operator fun invoke(git: Git, diffType: DiffType): DiffEntry
}

class GetDiffEntryFromDiffTypeGitAction @Inject constructor(
    private val getDiffEntryFromStatusEntryGitAction: GetDiffEntryFromStatusEntryGitAction,
) : IGetDiffEntryFromDiffTypeGitAction {
    override suspend operator fun invoke(git: Git, diffType: DiffType): DiffEntry {
        return when (diffType) {
            is DiffType.CommitDiff -> diffType.diffEntry
            is DiffType.UncommittedDiff -> getDiffEntryFromStatusEntryGitAction(git, diffType.isStagedDiff, diffType.statusEntry)
        }
    }
}
