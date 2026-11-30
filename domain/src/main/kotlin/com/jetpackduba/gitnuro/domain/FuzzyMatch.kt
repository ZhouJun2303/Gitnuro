package com.jetpackduba.gitnuro.domain

/**
 * Fuzzy matching used by Quick Launch.
 *
 * The query must be a case-insensitive subsequence of the candidate, but every matched character
 * contributes to the final score:
 *
 * - consecutive matches score higher than scattered ones;
 * - matches at the beginning of the string, after a separator or at a camel-case hump get a bonus;
 * - an earlier first match and a shorter candidate get a small penalty reduction.
 *
 * A higher score means a better match. [fuzzyScore] returns `null` when the query does not match at
 * all and `0` for a blank query, which means "no filter, keep the original order".
 */
object FuzzyMatch {
    private const val MATCH_SCORE = 10
    private const val CONSECUTIVE_BONUS = 12
    private const val GAP_PENALTY = 1
    private const val MAX_GAP_PENALTY = 20
    private const val POSITION_PENALTY = 1
    private const val MAX_POSITION_PENALTY = 40
    private const val LENGTH_PENALTY_DIVISOR = 4
    private const val START_BOUNDARY_BONUS = 25
    private const val SEPARATOR_BOUNDARY_BONUS = 20
    private const val CAMEL_CASE_BOUNDARY_BONUS = 15
    private const val PREFIX_BONUS = 30
    private const val EXACT_MATCH_BONUS = 100

    private val separators = charArrayOf(' ', '/', '\\', '.', '_', '-')

    fun fuzzyScore(query: String, candidate: String): Int? {
        val trimmedQuery = query.trim()

        if (trimmedQuery.isEmpty()) {
            return 0
        }

        if (candidate.isEmpty()) {
            return null
        }

        var queryIndex = 0
        var previousMatchIndex = -2
        var firstMatchIndex = -1
        var score = 0

        for (candidateIndex in candidate.indices) {
            if (queryIndex == trimmedQuery.length) break

            if (!candidate[candidateIndex].equals(trimmedQuery[queryIndex], ignoreCase = true)) {
                continue
            }

            if (firstMatchIndex == -1) {
                firstMatchIndex = candidateIndex
            }

            score += MATCH_SCORE

            if (candidateIndex == previousMatchIndex + 1) {
                score += CONSECUTIVE_BONUS
            } else if (previousMatchIndex >= 0) {
                val gap = candidateIndex - previousMatchIndex - 1
                score -= minOf(gap, MAX_GAP_PENALTY) * GAP_PENALTY
            }

            score += boundaryBonus(candidate, candidateIndex)
            previousMatchIndex = candidateIndex
            queryIndex++
        }

        if (queryIndex < trimmedQuery.length) {
            return null
        }

        score -= minOf(firstMatchIndex, MAX_POSITION_PENALTY) * POSITION_PENALTY
        score -= candidate.length / LENGTH_PENALTY_DIVISOR

        if (candidate.startsWith(trimmedQuery, ignoreCase = true)) {
            score += PREFIX_BONUS
        }

        if (candidate.equals(trimmedQuery, ignoreCase = true)) {
            score += EXACT_MATCH_BONUS
        }

        return score
    }

    private fun boundaryBonus(candidate: String, index: Int): Int {
        if (index == 0) {
            return START_BOUNDARY_BONUS
        }

        val previous = candidate[index - 1]
        val current = candidate[index]

        return when {
            previous in separators -> SEPARATOR_BOUNDARY_BONUS
            previous.isLowerCase() && current.isUpperCase() -> CAMEL_CASE_BOUNDARY_BONUS
            else -> 0
        }
    }
}
