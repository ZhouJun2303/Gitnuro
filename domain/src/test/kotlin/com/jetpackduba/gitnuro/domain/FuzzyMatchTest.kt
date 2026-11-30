package com.jetpackduba.gitnuro.domain

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNotNull
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class FuzzyMatchTest {
    @Test
    fun `exact match scores higher than a prefix match`() {
        val exact = FuzzyMatch.fuzzyScore("repository", "repository")
        val prefix = FuzzyMatch.fuzzyScore("repository", "repository-extra")

        assertNotNull(exact)
        assertNotNull(prefix)
        assertTrue(exact!! > prefix!!)
    }

    @Test
    fun `prefix match scores higher than a middle subsequence`() {
        val prefix = FuzzyMatch.fuzzyScore("ab", "abxxxx")
        val middle = FuzzyMatch.fuzzyScore("ab", "xxabxx")

        assertNotNull(prefix)
        assertNotNull(middle)
        assertTrue(prefix!! > middle!!)
    }

    @Test
    fun `plain subsequence matches even with skipped characters`() {
        val score = FuzzyMatch.fuzzyScore("qb", "quick-branch")

        assertNotNull(score)
        assertTrue(score!! > 0)
    }

    @Test
    fun `matching is case insensitive`() {
        val upperCase = FuzzyMatch.fuzzyScore("REP", "repository")
        val lowerCase = FuzzyMatch.fuzzyScore("rep", "repository")

        assertNotNull(upperCase)
        assertEquals(lowerCase, upperCase)
    }

    @Test
    fun `consecutive matches score higher than scattered ones`() {
        val consecutive = FuzzyMatch.fuzzyScore("abc", "abcxx")
        val scattered = FuzzyMatch.fuzzyScore("abc", "axbxc")

        assertNotNull(consecutive)
        assertNotNull(scattered)
        assertTrue(consecutive!! > scattered!!)
    }

    @Test
    fun `camel case boundaries score higher than plain characters`() {
        val camelCase = FuzzyMatch.fuzzyScore("fb", "fooBar")
        val plain = FuzzyMatch.fuzzyScore("fb", "foobar")

        assertNotNull(camelCase)
        assertNotNull(plain)
        assertTrue(camelCase!! > plain!!)
    }

    @Test
    fun `separator boundaries score higher than plain characters`() {
        val separator = FuzzyMatch.fuzzyScore("ab", "a/b")
        val plain = FuzzyMatch.fuzzyScore("ab", "axb")

        assertNotNull(separator)
        assertNotNull(plain)
        assertTrue(separator!! > plain!!)
    }

    @Test
    fun `shorter candidates get a small advantage`() {
        val short = FuzzyMatch.fuzzyScore("ab", "abc")
        val long = FuzzyMatch.fuzzyScore("ab", "abcxxxxxxxxxxxxxxxxxxxxxxxxxxxx")

        assertNotNull(short)
        assertNotNull(long)
        assertTrue(short!! > long!!)
    }

    @Test
    fun `non matching query returns null`() {
        assertNull(FuzzyMatch.fuzzyScore("xyz", "repository"))
        assertNull(FuzzyMatch.fuzzyScore("repp", "repository"))
        assertNull(FuzzyMatch.fuzzyScore("rep", ""))
    }

    @Test
    fun `blank query returns zero`() {
        assertEquals(0, FuzzyMatch.fuzzyScore("", "anything"))
        assertEquals(0, FuzzyMatch.fuzzyScore("   ", "anything"))
    }

    @Test
    fun `sorting by score puts prefixes first`() {
        val candidates = listOf(
            "my-feature-branch",
            "feature/awesome",
            "feature",
            "feature-testing",
        )

        val sorted = candidates
            .mapNotNull { candidate -> FuzzyMatch.fuzzyScore("feat", candidate)?.let { candidate to it } }
            .sortedByDescending { it.second }
            .map { it.first }

        assertEquals("feature", sorted.first())
        assertTrue(sorted.indexOf("feature-testing") < sorted.indexOf("my-feature-branch"))
    }
}
