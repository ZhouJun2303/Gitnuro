package com.jetpackduba.gitnuro.domain

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.models.Commit
import com.jetpackduba.gitnuro.domain.models.GraphCommits
import com.jetpackduba.gitnuro.domain.models.emptyIdentity
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import javax.inject.Provider

class GraphLogGeneratorTest {
    @Test
    fun `linear history keeps every commit in lane 0`() = runBlocking {
        val history = (0 until 10).map { index ->
            val parentHashes = if (index < 9) listOf("c${index + 1}") else emptyList()
            commit("c$index", parentHashes)
        }
        val generator = generatorFor(history)

        val result = generate(generator)

        assertEquals((0 until 10).map { "c$it" }, result.commits.keys.toList())
        assertTrue(result.commits.values.all { it.lane == 0 })
        assertEquals(0, result.maxLane)
    }

    @Test
    fun `branched history assigns the expected lanes`() = runBlocking {
        val history = listOf(
            commit("c0", listOf("c1", "b1")),
            commit("c1", listOf("c2")),
            commit("b1", listOf("b2")),
            commit("c2"),
            commit("b2"),
        )
        val generator = generatorFor(history)

        val result = generate(generator)

        val lanesByHash = result.commits.mapValues { (_, graphCommit) -> graphCommit.lane }
        assertEquals(
            mapOf("c0" to 0, "c1" to 0, "b1" to 1, "c2" to 0, "b2" to 1),
            lanesByHash,
        )
        assertEquals(1, result.maxLane)
    }

    @Test
    fun `lane count stays bounded when a merge has more branches than MAX_LANES`() = runBlocking {
        val parentHashes = (0 until 250).map { "p$it" }
        val history = listOf(commit("merge", parentHashes)) +
                parentHashes.map { parentHash -> commit(parentHash) }
        val generator = generatorFor(history)

        val result = generate(generator)

        assertEquals(history.size, result.commits.size)
        assertTrue(result.commits.values.all { it.lane in 0 until 200 })
        assertTrue(result.maxLane in 0 until 200)
    }

    @Test
    fun `pagination keeps the maximum lane of the previous pages`() = runBlocking {
        val firstPageHistory = listOf(
            commit("c0", listOf("c1", "b1", "b2", "b3", "b4", "b5", "b6")),
            commit("c1"),
            commit("b1"),
            commit("b2"),
            commit("b3"),
            commit("b4"),
            commit("b5"),
            commit("b6"),
        )
        val secondPageHistory = listOf(commit("c2"))

        var walkerIndex = 0
        val walkers = listOf(
            FakeGraphRevWalker(firstPageHistory),
            FakeGraphRevWalker(secondPageHistory),
        )
        val generator = GraphLogGenerator(Provider<GraphRevWalker> { walkers[walkerIndex++] })

        val firstPage = generate(generator)
        assertEquals(6, firstPage.maxLane)

        val secondPage = generate(generator, pagination = Pagination.Paginated(firstPage))

        assertEquals(
            listOf("c0", "c1", "b1", "b2", "b3", "b4", "b5", "b6", "c2"),
            secondPage.commits.keys.toList(),
        )
        assertEquals(0, secondPage.commits["c2"]?.lane ?: -1)
        assertEquals(6, secondPage.maxLane)
        assertTrue(secondPage.maxLane >= firstPage.maxLane)
    }

    private fun generatorFor(history: List<Commit>): GraphLogGenerator {
        val walker = FakeGraphRevWalker(history)
        return GraphLogGenerator(Provider<GraphRevWalker> { walker })
    }

    private suspend fun generate(
        generator: GraphLogGenerator,
        pagination: Pagination = Pagination.None,
    ): GraphCommits = generator.generate(
        repository = "test-repository",
        maxCommits = 2000,
        hashes = emptyList(),
        stashes = HashSet(),
        forcedFirstLaneBranchHash = null,
        pagination = pagination,
    )

    private fun commit(hash: String, parents: List<String> = emptyList()) = Commit(
        hash = hash,
        message = "Commit $hash",
        committer = emptyIdentity(),
        author = emptyIdentity(),
        date = 0L,
        parentsHashes = parents,
    )

    private class FakeGraphRevWalker(
        private val commits: List<Commit>,
    ) : GraphRevWalker {
        override fun iterator(): Iterator<Commit> = commits.iterator()

        override fun close() = Unit

        override suspend fun prepare(
            repository: String,
            startingCommits: List<String>,
        ): Either<Unit, GitError> = Either.Ok(Unit)
    }
}
