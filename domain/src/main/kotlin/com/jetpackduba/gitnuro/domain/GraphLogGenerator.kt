package com.jetpackduba.gitnuro.domain

import com.jetpackduba.gitnuro.common.TabScope
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.models.Commit
import com.jetpackduba.gitnuro.domain.models.GraphCommit
import com.jetpackduba.gitnuro.domain.models.GraphCommits
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.io.Closeable
import java.util.TreeSet
import javax.inject.Inject
import javax.inject.Provider
import kotlin.math.max

/**
 * Maximum number of lanes (columns) the graph can use, matching Fork's limit. Histories with more
 * simultaneous branches reuse the last lane so that all per-commit lane computations stay bounded.
 */
private const val MAX_LANES = 200

@TabScope
class GraphLogGenerator @Inject constructor(
    private val graphRevWalkerProvider: Provider<GraphRevWalker>,
) {
    // Key -> Reserved lane index. Value -> Commit that is reserved for
    private val reservedLanes = mutableMapOf<Int, String>()

    // Reverse index: hash -> reserved lane indexes (sorted). Keeps getReservedLanesForHash O(k)
    // instead of scanning every reserved lane for every commit.
    private val reservedLanesByHash = mutableMapOf<String, TreeSet<Int>>()

    private val commitsToSkip = mutableSetOf<String>()

    // A refresh (Pagination.None) and a pagination (Pagination.Paginated) may overlap, and both
    // mutate the reserved lanes above. Serialize them so the shared state is never corrupted.
    private val generationMutex = Mutex()

    suspend fun generate(
        repository: String,
        maxCommits: Int,
        hashes: List<String>,
        stashes: HashSet<String>,
        forcedFirstLaneBranchHash: String?,
        pagination: Pagination,
    ): GraphCommits = generationMutex.withLock {
        val graphRevWalker = graphRevWalkerProvider.get()
        val previousCommitsCount: Int

        when (pagination) {
            Pagination.None -> {
                graphRevWalker.prepare(repository, hashes)
                reservedLanes.clear()
                reservedLanesByHash.clear()
                previousCommitsCount = 0
                // Reserving first lane only can happen when getting new data, not from pagination
                if (forcedFirstLaneBranchHash != null) {
                    reserve(forcedFirstLaneBranchHash, 0)
                }
            }

            is Pagination.Paginated -> {
                val startingPoints = reservedLanes.values
                val hashesNotAlreadyPresent = hashes.filter { !pagination.data.containsKey(it) }
                previousCommitsCount = pagination.data.count()
                graphRevWalker.prepare(repository, startingPoints + hashesNotAlreadyPresent)
            }
        }

        val commits = LinkedHashMap<String, GraphCommit>()
        var maxLane = 0

        graphRevWalker.use {
            for (commit in graphRevWalker.iterator()) {
                if (commitsToSkip.contains(commit.hash)) {
                    commitsToSkip.remove(commit.hash)
                    continue
                }

                val graphCommit = createCommit(commit, stashes, forcedFirstLaneBranchHash)

                commits[graphCommit.hash] = graphCommit
                maxLane = max(maxLane, graphCommit.lane)

                if ((previousCommitsCount + commits.count()) > maxCommits) break
            }
        }

        when (pagination) {
            Pagination.None -> GraphCommits(commits, maxLane = maxLane)
            is Pagination.Paginated -> {
                val allCommits = LinkedHashMap(pagination.data).apply {
                    putAll(commits)
                }
                // New pages may not use as many lanes as the previous ones, so keep the maximum
                // seen so far instead of only the lanes used by this batch.
                GraphCommits(allCommits, maxLane = max(pagination.data.maxLane, maxLane))
            }
        }
    }

    private fun createCommit(
        commit: Commit,
        stashes: HashSet<String>,
        forcedFirstLaneBranchHash: String?
    ): GraphCommit {
        val reservedLanesForCommit = getReservedLanesForHash(commit.hash)

        val lane = if (reservedLanesForCommit.isEmpty()) {
            nextAvailableLane()
        } else {
            reservedLanesForCommit.first()
        }

        val forkingOffLanes = reservedLanesForCommit.drop(1)
        val passingLanes = this.reservedLanes.keys - reservedLanesForCommit.toSet()
        val mergingLanes = mutableListOf<Int>()

        if (commit.parentsHashes.isNotEmpty()) {
            reserve(commit.parentsHashes.first(), lane)

            val parentHashesWithoutFirst = commit.parentsHashes.drop(1)
            val isStash = stashes.contains(commit.hash)

            if (parentHashesWithoutFirst.isNotEmpty() && !isStash) {
                for (hash in parentHashesWithoutFirst) {
                    val reservedLanes = getReservedLanesForHash(hash, remove = false)

                    val lane = if (reservedLanes.isEmpty()) {
                        val newLane = nextAvailableLane(lane)
                        reserve(hash, newLane)

                        newLane
                    } else {
                        reservedLanes.first()
                    }

                    mergingLanes.add(lane)
                }
            } else if (isStash) {
                commitsToSkip.addAll(parentHashesWithoutFirst)
            }
        }


        val c = GraphCommit(
            commit = commit,
            lane = lane,
            passingLanes = passingLanes.toList(),
            mergingLanes = mergingLanes,
            forkingOffLanes = forkingOffLanes,
            childCount = if (forcedFirstLaneBranchHash == commit.hash) 1 else reservedLanesForCommit.count(),
        )
        return c
    }

    private fun getReservedLanesForHash(hash: String, remove: Boolean = true): List<Int> {
        val lanes = reservedLanesByHash[hash]?.toList().orEmpty()

        if (remove) {
            for (lane in lanes) {
                reservedLanes.remove(lane)
            }
            reservedLanesByHash.remove(hash)
        }

        return lanes
    }

    private fun reserve(hash: String, lane: Int) {
        // Never index a lane outside the bound, even if a caller passes a stale value.
        if (lane !in 0 until MAX_LANES) {
            return
        }

        val previousHash = reservedLanes.put(lane, hash)

        if (previousHash != null && previousHash != hash) {
            val previousHashLanes = reservedLanesByHash[previousHash]

            if (previousHashLanes != null) {
                previousHashLanes.remove(lane)

                if (previousHashLanes.isEmpty()) {
                    reservedLanesByHash.remove(previousHash)
                }
            }
        }

        reservedLanesByHash.getOrPut(hash) { TreeSet() }.add(lane)
    }

    private fun nextAvailableLane(min: Int = 0): Int {
        if (min == 0 && reservedLanes.isEmpty()) {
            return 0
        }

        var lane = min.coerceIn(0, MAX_LANES - 1)

        while (lane < MAX_LANES && reservedLanes.containsKey(lane)) {
            lane++
        }

        // Every lane is in use: reuse the last one. Branches will visually merge, but the graph
        // stays bounded and no lane >= MAX_LANES is ever reserved.
        return if (lane < MAX_LANES) lane else MAX_LANES - 1
    }
}

data class ReservedLane(
    val reservedFor: String,
    val reservedBy: String,
)

sealed interface Pagination {
    data object None : Pagination
    data class Paginated(val data: GraphCommits) : Pagination
}

interface GraphRevWalker : Iterable<Commit>, Closeable {
    suspend fun prepare(repository: String, startingCommits: List<String>): Either<Unit, GitError>
}
