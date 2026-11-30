package com.jetpackduba.gitnuro.data.git.diff

import com.jetpackduba.gitnuro.domain.extensions.filePath
import com.jetpackduba.gitnuro.domain.models.EntryContent
import com.jetpackduba.gitnuro.data.git.RawFileManager
import com.jetpackduba.gitnuro.domain.interfaces.IGetDiffContentGitAction
import com.jetpackduba.gitnuro.domain.models.DiffContent
import org.eclipse.jgit.diff.DiffEntry
import org.eclipse.jgit.diff.DiffFormatter
import org.eclipse.jgit.lib.Repository
import org.eclipse.jgit.treewalk.AbstractTreeIterator
import org.eclipse.jgit.treewalk.filter.PathFilter
import java.io.ByteArrayOutputStream
import java.io.InvalidObjectException
import javax.inject.Inject

class GetDiffContentGitAction @Inject constructor(
    private val rawFileManager: RawFileManager,
) : IGetDiffContentGitAction {
    override operator fun invoke(
        repository: Repository,
        diffEntry: DiffEntry,
        oldTreeIterator: AbstractTreeIterator?,
        newTreeIterator: AbstractTreeIterator?,
        forceLoadLargeDiff: Boolean,
    ): DiffContent {
        // DiffFormatter requires an output stream, but toFileHeader does not write the patch to it.
        val outputStream = ByteArrayOutputStream()

        val fileHeader = DiffFormatter(outputStream).use { diffFormatter ->
            diffFormatter.setRepository(repository)
            diffFormatter.pathFilter = PathFilter.create(diffEntry.filePath)

            if (oldTreeIterator != null && newTreeIterator != null) {
                // Required even though the returned DiffEntry list is not used: DiffFormatter.setRepository()
                // only configures a reader-based ContentSource.Pair, so open() of a working-tree entry would
                // resolve the "new" side against the object database instead of the file system. scan() is the
                // only public API that installs a ContentSource backed by the WorkingTreeIterator (see
                // DiffFormatter.source(AbstractTreeIterator) and toFileHeader(DiffEntry)).
                diffFormatter.scan(oldTreeIterator, newTreeIterator)
            }

            diffFormatter.toFileHeader(diffEntry)
        }

        val rawOld = rawFileManager.getRawContent(
            repository,
            DiffEntry.Side.OLD,
            diffEntry,
            oldTreeIterator,
            newTreeIterator,
            forceLoadLargeDiff,
        )
        val rawNew = rawFileManager.getRawContent(
            repository,
            DiffEntry.Side.NEW,
            diffEntry,
            oldTreeIterator,
            newTreeIterator,
            forceLoadLargeDiff,
        )

        if (rawOld == EntryContent.InvalidObjectBlob || rawNew == EntryContent.InvalidObjectBlob)
            throw InvalidObjectException("Invalid object in diff format")

        return DiffContent(fileHeader, rawOld, rawNew)
    }
}