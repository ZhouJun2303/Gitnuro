package com.jetpackduba.gitnuro.data.git.worktree

import com.jetpackduba.gitnuro.domain.models.WorktreeInfo

/**
 * Parses the output of `git worktree list --porcelain`.
 *
 * The output contains one block per worktree, separated by a blank line. Each block starts with a
 * `worktree <path>` line and can contain `HEAD`, `branch`, `bare`, `detached`, `locked` and
 * `prunable` attributes.
 */
object WorktreePorcelainParser {
    private const val WORKTREE_PREFIX = "worktree "
    private const val HEAD_PREFIX = "HEAD "
    private const val BRANCH_PREFIX = "branch "
    private const val LOCAL_BRANCH_REF_PREFIX = "refs/heads/"
    private const val BARE = "bare"
    private const val DETACHED = "detached"
    private const val LOCKED = "locked"
    private const val PRUNABLE = "prunable"

    fun parse(porcelainOutput: String): List<WorktreeInfo> {
        val blocks = mutableListOf<List<String>>()
        val currentBlock = mutableListOf<String>()

        for (rawLine in porcelainOutput.lineSequence()) {
            val line = rawLine.trimEnd('\r')

            if (line.isBlank()) {
                if (currentBlock.isNotEmpty()) {
                    blocks.add(currentBlock.toList())
                    currentBlock.clear()
                }
            } else {
                currentBlock.add(line)
            }
        }

        if (currentBlock.isNotEmpty()) {
            blocks.add(currentBlock.toList())
        }

        return blocks.mapNotNull(::parseBlock)
    }

    private fun parseBlock(lines: List<String>): WorktreeInfo? {
        var path: String? = null
        var head: String? = null
        var branch: String? = null
        var isBare = false
        var isDetached = false
        var isLocked = false
        var isPrunable = false

        for (line in lines) {
            when {
                line.startsWith(WORKTREE_PREFIX) ->
                    path = line.removePrefix(WORKTREE_PREFIX).trim()

                line.startsWith(HEAD_PREFIX) ->
                    head = line.removePrefix(HEAD_PREFIX).trim()

                line.startsWith(BRANCH_PREFIX) ->
                    branch = line.removePrefix(BRANCH_PREFIX).trim()
                        .removePrefix(LOCAL_BRANCH_REF_PREFIX)

                line == BARE -> isBare = true
                line == DETACHED -> isDetached = true
                line == LOCKED || line.startsWith("$LOCKED ") -> isLocked = true
                line == PRUNABLE || line.startsWith("$PRUNABLE ") -> isPrunable = true
            }
        }

        val worktreePath = path?.takeIf { it.isNotEmpty() } ?: return null

        return WorktreeInfo(
            path = worktreePath,
            head = head?.takeIf { it.isNotEmpty() },
            branch = branch?.takeIf { it.isNotEmpty() },
            isBare = isBare,
            isDetached = isDetached,
            isLocked = isLocked,
            isPrunable = isPrunable,
        )
    }
}
