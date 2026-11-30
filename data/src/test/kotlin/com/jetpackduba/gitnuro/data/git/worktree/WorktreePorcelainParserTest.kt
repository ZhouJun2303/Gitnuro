package com.jetpackduba.gitnuro.data.git.worktree

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class WorktreePorcelainParserTest {
    @Test
    fun `parses the main and linked worktrees`() {
        val output = """
            worktree /repo/main
            HEAD 1111111111111111111111111111111111111111
            branch refs/heads/main

            worktree /repo/feature/login
            HEAD 2222222222222222222222222222222222222222
            branch refs/heads/feature/login
        """.trimIndent() + "\n"

        val worktrees = WorktreePorcelainParser.parse(output)

        assertEquals(2, worktrees.size)

        val main = worktrees[0]
        assertEquals("/repo/main", main.path)
        assertEquals("1111111", main.shortHead)
        assertEquals("main", main.branch)
        assertFalse(main.isBare)
        assertFalse(main.isDetached)
        assertFalse(main.isLocked)
        assertFalse(main.isPrunable)

        val feature = worktrees[1]
        assertEquals("/repo/feature/login", feature.path)
        assertEquals("feature/login", feature.branch)
    }

    @Test
    fun `parses detached locked prunable and bare flags`() {
        val output = """
            worktree /repo/detached
            HEAD 3333333333333333333333333333333333333333
            detached
            locked in use by another process
            prunable gitdir file points to non-existent location

            worktree /repo/bare.git
            bare
        """.trimIndent()

        val worktrees = WorktreePorcelainParser.parse(output)

        assertEquals(2, worktrees.size)

        val detached = worktrees[0]
        assertTrue(detached.isDetached)
        assertTrue(detached.isLocked)
        assertTrue(detached.isPrunable)
        assertFalse(detached.isBare)

        val bare = worktrees[1]
        assertTrue(bare.isBare)
    }

    @Test
    fun `accepts a lock line without a reason`() {
        val output = """
            worktree /repo/locked
            HEAD 4444444444444444444444444444444444444444
            locked
        """.trimIndent()

        val worktrees = WorktreePorcelainParser.parse(output)

        assertEquals(1, worktrees.size)
        assertTrue(worktrees[0].isLocked)
    }

    @Test
    fun `ignores carriage returns from Windows output`() {
        val output = "worktree C:\\repos\\main\r\n" +
                "HEAD 5555555555555555555555555555555555555555\r\n" +
                "branch refs/heads/main\r\n"

        val worktrees = WorktreePorcelainParser.parse(output)

        assertEquals(1, worktrees.size)
        assertEquals("C:\\repos\\main", worktrees[0].path)
        assertEquals("main", worktrees[0].branch)
        assertEquals("5555555", worktrees[0].shortHead)
    }

    @Test
    fun `ignores blocks that do not declare a worktree`() {
        val output = """
            HEAD 6666666666666666666666666666666666666666
            branch refs/heads/orphan
        """.trimIndent()

        assertTrue(WorktreePorcelainParser.parse(output).isEmpty())
    }

    @Test
    fun `returns an empty list for empty output`() {
        assertTrue(WorktreePorcelainParser.parse("").isEmpty())
        assertTrue(WorktreePorcelainParser.parse("\n\n").isEmpty())
    }
}
