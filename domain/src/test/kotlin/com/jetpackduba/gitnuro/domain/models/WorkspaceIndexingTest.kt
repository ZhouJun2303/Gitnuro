package com.jetpackduba.gitnuro.domain.models

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class WorkspaceIndexingTest {

    @Test
    fun `workspace roots survive an encode decode round trip`() {
        val roots = listOf(
            WorkspaceRoot(id = "one", name = "Work", path = "C:\\work"),
            WorkspaceRoot(id = "two", name = "个人 项目", path = "/home/user/项目 \"quoted\""),
        )

        assertEquals(roots, WorkspaceIndexing.decodeRoots(WorkspaceIndexing.encodeRoots(roots)))
    }

    @Test
    fun `missing raw value decodes to an empty list`() {
        assertEquals(emptyList<WorkspaceRoot>(), WorkspaceIndexing.decodeRoots(null))
        assertEquals(emptyList<WorkspaceRoot>(), WorkspaceIndexing.decodeRoots(""))
        assertEquals(emptyList<WorkspaceRoot>(), WorkspaceIndexing.decodeRoots("   "))
    }

    @Test
    fun `malformed json decodes to an empty list instead of throwing`() {
        assertEquals(emptyList<WorkspaceRoot>(), WorkspaceIndexing.decodeRoots("{not valid json"))
        assertEquals(emptyList<WorkspaceRoot>(), WorkspaceIndexing.decodeRoots("""{"path":"/root"}"""))
    }

    @Test
    fun `unknown keys are ignored and roots without a path are dropped`() {
        val raw = """[
            {"id":"one","name":"Work","path":"/work","color":"blue"},
            {"id":"two","name":"No path","path":""}
        ]"""

        assertEquals(
            listOf(WorkspaceRoot(id = "one", name = "Work", path = "/work")),
            WorkspaceIndexing.decodeRoots(raw),
        )
    }

    @Test
    fun `scan results are sorted by root name ignoring case with path as tie-breaker`() {
        val results = listOf(
            WorkspaceScanResult(root = root("b", "zeta", "/z"), entries = emptyList()),
            WorkspaceScanResult(root = root("c", "Alpha", "/c"), entries = emptyList()),
            WorkspaceScanResult(root = root("a", "alpha", "/a"), entries = emptyList()),
        )

        val sortedIds = WorkspaceIndexing.sortResults(results).map { it.root.id }

        assertEquals(listOf("a", "c", "b"), sortedIds)
    }

    @Test
    fun `root path lookup honours the case sensitivity flag`() {
        val roots = listOf(WorkspaceRoot(id = "one", name = "Work", path = "C:\\Work"))

        assertTrue(WorkspaceIndexing.containsRootPath(roots, "c:\\work", ignoreCase = true))
        assertFalse(WorkspaceIndexing.containsRootPath(roots, "c:\\work", ignoreCase = false))
    }

    private fun root(id: String, name: String, path: String) = WorkspaceRoot(id = id, name = name, path = path)
}
