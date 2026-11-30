package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.models.Line

interface ITextDiffFromDiffLinesGitAction {
    /**
     * @param deadline Wall-clock time (in millis) after which the word-level diff should not be attempted.
     * Lines whose diff did not start before the deadline are returned unchanged.
     */
    operator fun invoke(lines: List<Line>, deadline: Long = Long.MAX_VALUE): List<Line>
}