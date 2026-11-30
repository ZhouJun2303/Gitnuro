package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.domain.models.LfsLockInfo
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class LfsLocksJsonParserTest {
    @Test
    fun `parses ids paths and owners`() {
        val output = """
            [
              {
                "id": "lock-1",
                "path": "assets/image.png",
                "locked_at": "2024-01-01T00:00:00Z",
                "owner": {"name": "alice"}
              },
              {
                "id": "lock-2",
                "path": "assets/video.mp4",
                "owner": {"name": "bob"}
              }
            ]
        """.trimIndent()

        val locks = LfsLocksJsonParser.parse(output)

        assertEquals(
            listOf(
                LfsLockInfo(id = "lock-1", path = "assets/image.png", ownerName = "alice"),
                LfsLockInfo(id = "lock-2", path = "assets/video.mp4", ownerName = "bob"),
            ),
            locks,
        )
    }

    @Test
    fun `owner is optional`() {
        val output = """[{"id":"lock-1","path":"assets/image.png"}]"""

        val locks = LfsLocksJsonParser.parse(output)

        assertEquals(1, locks.size)
        assertNull(locks[0].ownerName)
    }

    @Test
    fun `missing id is represented by an empty string`() {
        val output = """[{"path":"assets/image.png","owner":{"name":"alice"}}]"""

        val locks = LfsLocksJsonParser.parse(output)

        assertEquals("", locks[0].id)
    }

    @Test
    fun `ignores entries without a path`() {
        val output = """[{"id":"lock-1"},{"id":"lock-2","path":"assets/image.png"}]"""

        val locks = LfsLocksJsonParser.parse(output)

        assertEquals(1, locks.size)
        assertEquals("assets/image.png", locks[0].path)
    }

    @Test
    fun `returns an empty list for blank or empty output`() {
        assertTrue(LfsLocksJsonParser.parse("").isEmpty())
        assertTrue(LfsLocksJsonParser.parse("  \n ").isEmpty())
        assertTrue(LfsLocksJsonParser.parse("[]").isEmpty())
    }

    @Test
    fun `ignores unknown fields`() {
        val output = """[{"id":"lock-1","path":"assets/image.png","extra":{"nested":true},"owner":{"id":42,"name":"alice"}}]"""

        val locks = LfsLocksJsonParser.parse(output)

        assertEquals(1, locks.size)
        assertEquals("alice", locks[0].ownerName)
    }

    @Test
    fun `throws on malformed json`() {
        assertThrows(Exception::class.java) {
            LfsLocksJsonParser.parse("""[{"id":"lock-1","path":""")
        }
    }
}
