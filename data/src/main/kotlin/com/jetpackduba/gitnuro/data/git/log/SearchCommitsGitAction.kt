package com.jetpackduba.gitnuro.data.git.log

import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.mappers.JGitCommitMapper
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.CommitSearchMode
import com.jetpackduba.gitnuro.domain.interfaces.ISearchCommitsGitAction
import com.jetpackduba.gitnuro.domain.models.Commit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import org.eclipse.jgit.diff.DiffEntry
import org.eclipse.jgit.diff.DiffFormatter
import org.eclipse.jgit.diff.RawText
import org.eclipse.jgit.errors.BinaryBlobException
import org.eclipse.jgit.lib.AbbreviatedObjectId
import org.eclipse.jgit.lib.Constants
import org.eclipse.jgit.lib.FileMode
import org.eclipse.jgit.lib.ObjectId
import org.eclipse.jgit.lib.ObjectReader
import org.eclipse.jgit.lib.Ref
import org.eclipse.jgit.lib.Repository
import org.eclipse.jgit.patch.FileHeader
import org.eclipse.jgit.revwalk.RevCommit
import org.eclipse.jgit.revwalk.RevSort
import org.eclipse.jgit.revwalk.RevWalk
import org.eclipse.jgit.treewalk.EmptyTreeIterator
import org.eclipse.jgit.treewalk.TreeWalk
import org.eclipse.jgit.treewalk.filter.AndTreeFilter
import org.eclipse.jgit.treewalk.filter.PathFilter
import org.eclipse.jgit.treewalk.filter.TreeFilter
import java.io.OutputStream
import javax.inject.Inject

private const val TAG = "SearchCommitsGitAction"

/**
 * How many commits PATH and CONTENT searches may visit before giving up. A pathological repository
 * must not keep a diff scan running for an unbounded amount of time.
 */
private const val MAX_SCANNED_COMMITS = 20_000

/**
 * Blobs larger than this are treated as non-searchable for CONTENT searches. Binary blobs are
 * skipped as well.
 */
private const val MAX_CONTENT_FILE_SIZE = 2 * 1024 * 1024

class SearchCommitsGitAction @Inject constructor(
    private val jgit: JGit,
    private val commitMapper: JGitCommitMapper,
) : ISearchCommitsGitAction {
    override suspend operator fun invoke(
        repositoryPath: String,
        query: String,
        currentBranchOnly: Boolean,
        currentBranchHash: String?,
        mode: CommitSearchMode,
        limit: Int,
        onCommit: suspend (Commit) -> Unit,
    ): Either<Unit, GitError> = jgit.provide(repositoryPath) { git ->
        val trimmedQuery = query.trim()

        // An empty query would walk the entire repository, so it is treated as "no results".
        if (trimmedQuery.isEmpty() || limit <= 0) {
            return@provide
        }

        withContext(Dispatchers.IO) {
            val repository = git.repository
            val pathFilter = if (mode == CommitSearchMode.PATH) {
                createPathFilter(trimmedQuery)
            } else {
                null
            }
            val diffFormatter = if (mode == CommitSearchMode.CONTENT) {
                DiffFormatter(OutputStream.nullOutputStream()).apply {
                    setRepository(repository)
                    setDetectRenames(false)
                }
            } else {
                null
            }
            val objectReader = if (mode == CommitSearchMode.CONTENT) {
                repository.newObjectReader()
            } else {
                null
            }
            // Reused across commits so a PATH search does not open one ObjectReader per commit
            val contentTreeWalk = if (mode == CommitSearchMode.PATH) {
                TreeWalk(repository)
            } else {
                null
            }

            try {
                RevWalk(repository).use { revWalk ->
                    revWalk.sort(RevSort.TOPO, true)
                    revWalk.sort(RevSort.COMMIT_TIME_DESC, true)

                    if (currentBranchOnly && currentBranchHash != null) {
                        markCommitAsStart(revWalk, currentBranchHash)
                    } else {
                        markAllRefsAsStart(revWalk, repository)
                    }

                    var reportedCommits = 0
                    var scannedCommits = 0
                    var revCommit = revWalk.next()

                    while (revCommit != null && reportedCommits < limit) {
                        if (mode != CommitSearchMode.TEXT && scannedCommits >= MAX_SCANNED_COMMITS) {
                            break
                        }

                        scannedCommits++

                        // Allows collectLatest/LaunchedEffect cancellation to stop a long walk.
                        // CONTENT mode also checks for cancellation for every changed file.
                        currentCoroutineContext().ensureActive()

                        val matches = when (mode) {
                            CommitSearchMode.TEXT -> matchesText(revCommit, trimmedQuery)

                            CommitSearchMode.PATH -> pathMatches(
                                treeWalk = checkNotNull(contentTreeWalk),
                                commit = revCommit,
                                pathFilter = pathFilter,
                                pathQuery = trimmedQuery,
                            )

                            CommitSearchMode.CONTENT -> contentMatches(
                                diffFormatter = checkNotNull(diffFormatter),
                                objectReader = checkNotNull(objectReader),
                                commit = revCommit,
                                contentQuery = trimmedQuery,
                            )
                        }

                        if (matches) {
                            onCommit(commitMapper.toDomain(revCommit))
                            reportedCommits++
                        }

                        revCommit = revWalk.next()
                    }
                }
            } finally {
                diffFormatter?.close()
                objectReader?.close()
                contentTreeWalk?.close()
            }
        }
    }

    /**
     * Starts the walk from every ref in the repository (branches, remote branches, tags...) plus HEAD.
     * A ref that cannot be resolved or does not point to a commit (for example, a tag pointing to a
     * blob) is skipped instead of aborting the whole search.
     */
    private fun markAllRefsAsStart(revWalk: RevWalk, repository: Repository) {
        val refs = try {
            repository.refDatabase.getRefsByPrefix(Constants.R_REFS)
        } catch (e: Exception) {
            printError(TAG, "Could not list repository refs: ${e.message}", e)
            emptyList()
        }

        for (ref in refs) {
            markRefAsStart(revWalk, repository, ref)
        }

        // getRefsByPrefix(R_REFS) does not include HEAD, so the checked out commit is added explicitly.
        try {
            val headId = repository.resolve(Constants.HEAD)

            if (headId != null) {
                revWalk.markStart(revWalk.parseCommit(headId))
            }
        } catch (e: Exception) {
            printError(TAG, "Could not use HEAD as a search starting point: ${e.message}", e)
        }
    }

    private fun markRefAsStart(revWalk: RevWalk, repository: Repository, ref: Ref) {
        try {
            // Annotated tags point to a tag object, so the ref has to be peeled to get the commit.
            val peeledRef = repository.refDatabase.peel(ref)
            val objectId = peeledRef.peeledObjectId ?: peeledRef.objectId

            if (objectId != null) {
                revWalk.markStart(revWalk.parseCommit(objectId))
            }
        } catch (e: Exception) {
            printError(TAG, "Skipping ref ${ref.name} while searching commits: ${e.message}", e)
        }
    }

    private fun markCommitAsStart(revWalk: RevWalk, hash: String) {
        try {
            revWalk.markStart(revWalk.parseCommit(ObjectId.fromString(hash)))
        } catch (e: Exception) {
            printError(TAG, "Could not use commit $hash as a search starting point: ${e.message}", e)
        }
    }

    private fun matchesText(commit: RevCommit, query: String): Boolean {
        if (commit.fullMessage.contains(query, ignoreCase = true)) {
            return true
        }

        val author = commit.authorIdent

        if (author?.name.orEmpty().contains(query, ignoreCase = true) ||
            author?.emailAddress.orEmpty().contains(query, ignoreCase = true)
        ) {
            return true
        }

        val committer = commit.committerIdent

        if (committer?.name.orEmpty().contains(query, ignoreCase = true) ||
            committer?.emailAddress.orEmpty().contains(query, ignoreCase = true)
        ) {
            return true
        }

        return commit.name.startsWith(query, ignoreCase = true)
    }

    /**
     * A commit matches when its tree differs from the first parent's tree (or from an empty tree for
     * a root commit) under the requested path.
     */
    private suspend fun pathMatches(
        treeWalk: TreeWalk,
        commit: RevCommit,
        pathFilter: PathFilter?,
        pathQuery: String,
    ): Boolean {
        val parent = commit.parents.firstOrNull()

        treeWalk.reset()
        treeWalk.addTree(commit.tree)

        if (parent != null) {
            treeWalk.addTree(parent.tree)
        } else {
            // A root commit is compared against an empty tree, so every added path is a change
            treeWalk.addTree(EmptyTreeIterator())
        }

        treeWalk.isRecursive = true

        if (pathFilter != null) {
            treeWalk.filter = AndTreeFilter.create(pathFilter, TreeFilter.ANY_DIFF)
            return treeWalk.next()
        }

        // Fallback for queries that PathFilter cannot parse: compare changed paths as a
        // case-insensitive substring. The per-search scan cap bounds this expensive path.
        treeWalk.filter = TreeFilter.ANY_DIFF

        while (treeWalk.next()) {
            currentCoroutineContext().ensureActive()

            if (treeWalk.pathString.contains(pathQuery, ignoreCase = true)) {
                return true
            }
        }

        return false
    }

    /**
     * A commit matches when any file changed by it added or removed a line containing the query.
     * Files are compared against the first parent (or an empty tree for a root commit), renames are
     * not detected and binary/oversized files are skipped.
     */
    private suspend fun contentMatches(
        diffFormatter: DiffFormatter,
        objectReader: ObjectReader,
        commit: RevCommit,
        contentQuery: String,
    ): Boolean {
        val parentTree = commit.parents.firstOrNull()?.tree
        val entries = diffFormatter.scan(parentTree, commit.tree)

        for (entry in entries) {
            currentCoroutineContext().ensureActive()

            try {
                if (entry.oldMode == FileMode.GITLINK || entry.newMode == FileMode.GITLINK) {
                    continue
                }

                val header = diffFormatter.toFileHeader(entry)

                if (header.patchType == FileHeader.PatchType.BINARY) {
                    continue
                }

                val edits = header.toEditList()
                if (edits.isEmpty()) {
                    continue
                }

                val oldText = if (entry.changeType == DiffEntry.ChangeType.ADD) {
                    RawText.EMPTY_TEXT
                } else {
                    loadRawText(objectReader, entry.oldId) ?: continue
                }

                val newText = if (entry.changeType == DiffEntry.ChangeType.DELETE) {
                    RawText.EMPTY_TEXT
                } else {
                    loadRawText(objectReader, entry.newId) ?: continue
                }

                for (edit in edits) {
                    // Added lines are in the new text, removed lines are in the old one
                    if (containsQuery(newText, edit.beginB, edit.endB, contentQuery) ||
                        containsQuery(oldText, edit.beginA, edit.endA, contentQuery)
                    ) {
                        return true
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // A missing/broken blob must not abort the search of the remaining files
                printError(TAG, "Skipping ${entry.newPath} while searching file content: ${e.message}", e)
            }
        }

        return false
    }

    private fun createPathFilter(pathQuery: String): PathFilter? = try {
        PathFilter.create(pathQuery)
    } catch (e: Exception) {
        printError(TAG, "Could not parse \"$pathQuery\" as a path; falling back to changed-path matching", e)
        null
    }

    private fun loadRawText(objectReader: ObjectReader, id: AbbreviatedObjectId): RawText? {
        if (!id.isComplete) {
            return null
        }

        return try {
            val loader = objectReader.open(id.toObjectId(), Constants.OBJ_BLOB)
            RawText.load(loader, MAX_CONTENT_FILE_SIZE)
        } catch (e: BinaryBlobException) {
            // Binary content or a blob larger than the configured limit is skipped
            null
        }
    }

    private fun containsQuery(text: RawText, begin: Int, end: Int, query: String): Boolean {
        for (lineIndex in begin until end) {
            if (text.getString(lineIndex).contains(query, ignoreCase = true)) {
                return true
            }
        }

        return false
    }
}
