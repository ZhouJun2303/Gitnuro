package com.jetpackduba.gitnuro.ui.dialogs

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.jetpackduba.gitnuro.app.generated.resources.Res
import com.jetpackduba.gitnuro.app.generated.resources.close
import com.jetpackduba.gitnuro.app.generated.resources.folder_open
import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import com.jetpackduba.gitnuro.domain.models.WorkspaceIndexState
import com.jetpackduba.gitnuro.domain.models.WorkspaceRoot
import com.jetpackduba.gitnuro.domain.models.WorkspaceScanResult
import com.jetpackduba.gitnuro.extensions.backgroundIf
import com.jetpackduba.gitnuro.extensions.handMouseClickable
import com.jetpackduba.gitnuro.extensions.handOnHover
import com.jetpackduba.gitnuro.theme.backgroundSelected
import com.jetpackduba.gitnuro.theme.onBackgroundSecondary
import com.jetpackduba.gitnuro.theme.textButtonColors
import com.jetpackduba.gitnuro.ui.components.AdjustableOutlinedTextField
import com.jetpackduba.gitnuro.ui.dialogs.base.MaterialDialog
import org.jetbrains.compose.resources.painterResource

/**
 * Repositories & workspaces dialog. The top section manages the persisted workspace roots; the rest lists every
 * repository found under those roots, grouped by root. Rows open the repository in a new tab.
 */
@Composable
fun RepositoryIndexDialog(
    state: WorkspaceIndexState,
    workspaceRoots: List<WorkspaceRoot>,
    onOpenRepository: (RepositoryIndexEntry) -> Unit,
    onAddWorkspaceRoot: () -> Unit,
    onRemoveWorkspaceRoot: (String) -> Unit,
    onRefresh: () -> Unit,
    onDismiss: () -> Unit,
) {
    if (state is WorkspaceIndexState.Idle) return

    var filter by remember { mutableStateOf("") }
    val scrimInteractionSource = remember { MutableInteractionSource() }

    // Blocks interactions with the welcome page while the dialog is open.
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.4f))
            .clickable(
                interactionSource = scrimInteractionSource,
                indication = null,
                onClick = {},
            ),
        contentAlignment = Alignment.Center,
    ) {
        MaterialDialog(onCloseRequested = onDismiss) {
            Column(
                modifier = Modifier
                    .width(760.dp)
                    .height(600.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        painterResource(Res.drawable.folder_open),
                        contentDescription = null,
                        tint = MaterialTheme.colors.primaryVariant,
                        modifier = Modifier
                            .padding(end = 12.dp)
                            .size(28.dp),
                    )

                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            "Repositories & workspaces",
                            style = MaterialTheme.typography.h2,
                        )

                        Text(
                            repositoryIndexSummary(state, workspaceRoots.size),
                            style = MaterialTheme.typography.body2,
                            color = MaterialTheme.colors.onBackgroundSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }

                    IconButton(
                        onClick = onDismiss,
                        modifier = Modifier
                            .size(24.dp)
                            .handOnHover(),
                    ) {
                        Icon(
                            painterResource(Res.drawable.close),
                            contentDescription = "Close",
                            tint = MaterialTheme.colors.onBackgroundSecondary,
                        )
                    }
                }

                Spacer(modifier = Modifier.height(12.dp))

                WorkspaceRootsManager(
                    workspaceRoots = workspaceRoots,
                    isScanning = state is WorkspaceIndexState.Scanning,
                    canRefresh = workspaceRoots.isNotEmpty(),
                    onAddWorkspaceRoot = onAddWorkspaceRoot,
                    onRemoveWorkspaceRoot = onRemoveWorkspaceRoot,
                    onRefresh = onRefresh,
                )

                Spacer(modifier = Modifier.height(4.dp))

                Divider(color = MaterialTheme.colors.onBackground.copy(alpha = 0.1f))

                Spacer(modifier = Modifier.height(8.dp))

                when (state) {
                    WorkspaceIndexState.Idle -> Unit

                    WorkspaceIndexState.Scanning -> Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            CircularProgressIndicator(color = MaterialTheme.colors.primaryVariant)

                            Text(
                                "Scanning for Git repositories…",
                                style = MaterialTheme.typography.body1,
                                color = MaterialTheme.colors.onBackgroundSecondary,
                            )
                        }
                    }

                    is WorkspaceIndexState.Failed -> Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(
                                "Could not build the workspace index: ${state.message}",
                                style = MaterialTheme.typography.body1,
                                color = MaterialTheme.colors.error,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.padding(24.dp),
                            )

                            TextButton(onClick = onRefresh, colors = textButtonColors()) {
                                Text("Try again")
                            }
                        }
                    }

                    is WorkspaceIndexState.Loaded -> WorkspaceIndexResults(
                        state = state,
                        filter = filter,
                        onFilterChange = { filter = it },
                        onOpenRepository = onOpenRepository,
                    )
                }
            }
        }
    }
}

private fun repositoryIndexSummary(state: WorkspaceIndexState, workspaceCount: Int): String {
    return when (state) {
        WorkspaceIndexState.Idle -> ""
        WorkspaceIndexState.Scanning ->
            if (workspaceCount == 0) "Scanning…" else "Scanning ${workspaceCountText(workspaceCount)}…"
        is WorkspaceIndexState.Failed -> "Could not build the workspace index"
        is WorkspaceIndexState.Loaded -> {
            val repositoryCount = state.results.sumOf { it.entries.size }

            when {
                workspaceCount == 0 -> "No workspaces configured"
                state.elapsedMillis > 0L ->
                    "${workspaceCountText(workspaceCount)} · ${repositoryCountText(repositoryCount)} · scanned in ${state.elapsedMillis} ms"

                else -> "${workspaceCountText(workspaceCount)} · ${repositoryCountText(repositoryCount)}"
            }
        }
    }
}

private fun workspaceCountText(count: Int): String =
    if (count == 1) "1 workspace" else "$count workspaces"

private fun repositoryCountText(count: Int): String =
    if (count == 1) "1 repository" else "$count repositories"

@Composable
private fun WorkspaceRootsManager(
    workspaceRoots: List<WorkspaceRoot>,
    isScanning: Boolean,
    canRefresh: Boolean,
    onAddWorkspaceRoot: () -> Unit,
    onRemoveWorkspaceRoot: (String) -> Unit,
    onRefresh: () -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "Manage workspaces",
                style = MaterialTheme.typography.h3,
            )

            Spacer(modifier = Modifier.weight(1f))

            if (isScanning) {
                CircularProgressIndicator(
                    modifier = Modifier
                        .padding(end = 8.dp)
                        .size(16.dp),
                    color = MaterialTheme.colors.primaryVariant,
                    strokeWidth = 2.dp,
                )
            }

            TextButton(onClick = onAddWorkspaceRoot, colors = textButtonColors()) {
                Text("Add workspace root…")
            }

            TextButton(onClick = onRefresh, enabled = canRefresh, colors = textButtonColors()) {
                Text("Refresh all")
            }
        }

        if (workspaceRoots.isEmpty()) {
            Text(
                "No workspaces yet. Add a folder to index its Git repositories.",
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                modifier = Modifier.padding(top = 2.dp, bottom = 6.dp),
            )
        } else {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 130.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                workspaceRoots.forEach { root ->
                    WorkspaceRootRow(
                        root = root,
                        onRemove = { onRemoveWorkspaceRoot(root.id) },
                    )
                }
            }
        }
    }
}

@Composable
private fun WorkspaceRootRow(
    root: WorkspaceRoot,
    onRemove: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painterResource(Res.drawable.folder_open),
            contentDescription = null,
            tint = MaterialTheme.colors.primaryVariant,
            modifier = Modifier
                .padding(end = 8.dp)
                .size(18.dp),
        )

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = root.name,
                style = MaterialTheme.typography.body2,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Text(
                text = root.path,
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        IconButton(
            onClick = onRemove,
            modifier = Modifier
                .size(24.dp)
                .handOnHover(),
        ) {
            Icon(
                painterResource(Res.drawable.close),
                contentDescription = "Remove workspace",
                modifier = Modifier.size(18.dp),
                tint = MaterialTheme.colors.onBackgroundSecondary,
            )
        }
    }
}

@Composable
private fun WorkspaceIndexResults(
    state: WorkspaceIndexState.Loaded,
    filter: String,
    onFilterChange: (String) -> Unit,
    onOpenRepository: (RepositoryIndexEntry) -> Unit,
) {
    val results = state.results

    val filteredGroups = remember(filter, results) {
        val query = filter.trim()

        if (query.isEmpty()) {
            results.map { it to it.entries }
        } else {
            results.mapNotNull { result ->
                val matches = result.entries.filter { entry ->
                    entry.name.contains(query, ignoreCase = true) ||
                        entry.path.contains(query, ignoreCase = true)
                }

                if (matches.isEmpty()) null else result to matches
            }
        }
    }

    val matchedRepositoryCount = filteredGroups.sumOf { it.second.size }
    val totalRepositoryCount = results.sumOf { it.entries.size }

    if (results.isEmpty()) {
        // The management section above already explains that no workspace has been added yet.
        return
    }

    Column(modifier = Modifier.fillMaxSize()) {
        AdjustableOutlinedTextField(
            value = filter,
            onValueChange = onFilterChange,
            singleLine = true,
            hint = "Filter repositories by name or path",
            modifier = Modifier.fillMaxWidth(),
        )

        Spacer(modifier = Modifier.height(8.dp))

        if (filter.isNotBlank() && matchedRepositoryCount == 0) {
            Box(
                modifier = Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "No repositories match \"$filter\"",
                    style = MaterialTheme.typography.body1,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                )
            }
        } else {
            Text(
                if (filter.isBlank()) {
                    "${repositoryCountText(totalRepositoryCount)} in ${workspaceCountText(results.size)}"
                } else {
                    "$matchedRepositoryCount of $totalRepositoryCount repositories"
                },
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                modifier = Modifier.padding(bottom = 4.dp),
            )

            LazyColumn(modifier = Modifier.fillMaxSize()) {
                filteredGroups.forEach { (result, entries) ->
                    item(key = "workspace-${result.root.id}") {
                        WorkspaceGroupHeader(
                            result = result,
                            repositoryCount = entries.size,
                        )
                    }

                    when {
                        result.errorMessage != null -> item(key = "error-${result.root.id}") {
                            WorkspaceGroupMessage(
                                text = "Could not scan this workspace: ${result.errorMessage}",
                                color = MaterialTheme.colors.error,
                            )
                        }

                        entries.isEmpty() -> item(key = "empty-${result.root.id}") {
                            WorkspaceGroupMessage(
                                text = "No Git repositories found",
                                color = MaterialTheme.colors.onBackgroundSecondary,
                            )
                        }

                        else -> items(
                            items = entries,
                            key = { entry -> "repository-${result.root.id}:${entry.path}" },
                        ) { entry ->
                            RepositoryIndexRow(
                                entry = entry,
                                onOpen = { onOpenRepository(entry) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun WorkspaceGroupHeader(
    result: WorkspaceScanResult,
    repositoryCount: Int,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 12.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = result.root.name,
                style = MaterialTheme.typography.body1,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colors.primaryVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Text(
                text = result.root.path,
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        Text(
            text = repositoryCountText(repositoryCount),
            style = MaterialTheme.typography.body2,
            color = MaterialTheme.colors.onBackgroundSecondary,
        )
    }
}

@Composable
private fun WorkspaceGroupMessage(
    text: String,
    color: Color,
) {
    Text(
        text = text,
        style = MaterialTheme.typography.body2,
        color = color,
        modifier = Modifier.padding(start = 28.dp, top = 2.dp, bottom = 6.dp),
    )
}

@Composable
private fun RepositoryIndexRow(
    entry: RepositoryIndexEntry,
    onOpen: () -> Unit,
) {
    val hoverInteraction = remember { MutableInteractionSource() }
    val isHovered by hoverInteraction.collectIsHoveredAsState()

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .hoverable(hoverInteraction)
            .backgroundIf(isHovered, MaterialTheme.colors.backgroundSelected)
            .handMouseClickable { onOpen() }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painterResource(Res.drawable.folder_open),
            contentDescription = null,
            tint = MaterialTheme.colors.primaryVariant,
            modifier = Modifier
                .padding(end = 12.dp)
                .size(20.dp),
        )

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = entry.name,
                style = MaterialTheme.typography.body2,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colors.primaryVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Text(
                text = entry.path,
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
