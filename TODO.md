# TODO

## 待处理

- [ ] 用户反馈 2.0.21 界面卡死。Issue 日志显示主线程和 WebView 事件循环最长阻塞 13.5 秒（本次日志内 WebView 约 12 秒、主线程 7.5 秒），阻塞时没有 Git 命令在跑，Killer 推送未开启；同一日志还有 `staged_sizes` 长路径失败、未跟踪图片 `cat-file -s` 失败和 `awegit-errors` 超出 localStorage 配额。需要完整 `awegit-release.log` 或复现操作确认卡死时正在渲染的内容。

- [ ] 在混合 DPI 的双屏环境复测原生窗口跨屏恢复，采集带身份验证的远端和在线 LFS 长尾。本轮通过了双屏均为 100% 时的窗口恢复，以及 Windows MSI 提取版的匿名 Fetch。 [本轮桌面和网络测量](dev-docs/fork-client-comparison.md#2026-11-27-状态刷新与自定义推送复测对照-b5510493)。

## 最近完成

- [x] 同一仓库的多个窗口同时刷新时，取消旧预览会中断共用的工作树列表，报 `git worktree list --porcelain -z --expire=now failed`。工作树列表现在可以在取消预览后继续读取。修复见本条所在提交 `fix: 避免预览取消中断工作树列表`，回归见 `cancel_reads_leaves_a_shared_read_running`。

- [x] 主要面板和弹窗支持可配置的搜索、确认、浏览和页签切换，仓库管理器和命令历史支持快捷打开和键盘导航。主窗口检测到剪贴板里的 Git 仓库地址时打开预填的克隆弹窗，每个地址在同一运行期间只提示一次，已提示地址保存在内存中。实现见本条所在提交 `feat: 添加面板和弹窗快捷键与剪贴板克隆提示`。三主题回归见 `e2e/shortcuts.spec.ts` 的 `search follows the active panel and history shortcuts advance matches`、`scoped dialog keys respect the confirmation and search fields`、`keyboard opens and navigates the repository manager and command history` 和 `clipboard clone appears once per URL until the app restarts`。

- [x] 累计差异窗口的分栏 diff 里，默认只有左列能拖选和复制文本，点右列也切不过去。现在点击任一列都会把可选中侧切过去。修复见本条所在提交。回归见 `e2e/baseline.spec.ts` 的 `the cumulative split diff selects the clicked column`，以及三套主题的 `theme panel baseline diff`。

- [x] 累计差异等独立查看窗口里右键「在文本编辑工具中打开」没有反应：这些窗口的权限清单缺少 `allow-open-editor`，命令被 ACL 拒绝。另外，编辑器配置指向 Cursor 的 `resources/app/bin/cursor.cmd` 时会先经过 `cmd.exe` 和 Node 启动脚本，打开很慢；现在直接启动同安装目录的 `Cursor.exe`。修复见本条所在提交。回归见 `viewer_windows_cannot_run_writes`、`cursor_cli_shim_launches_the_app_executable` 和 `e2e/baseline.spec.ts` 的 `the cumulative diff line menu opens the configured editor`。

- [x] 暂存本地修改时累计差异窗口会自己退出基线视图，回落到普通提交详情，随后新增文件显示「这个视图里没有改动」：暂存会取消仓库里正在执行的读命令，基线窗口的 `commit_on_branch` 检查被中断后被当成「基线不在当前分支」，视图随即关闭并沿用基线文件列表去读基线提交的 diff。现在这个检查不进入可取消的读作用域，读取失败也不再当作基线失效。修复见本条所在提交。手动回归：在累计差异窗口打开时暂存任意文件，窗口保持「基线 → 工作区」视图。

- [x] 累计差异在独立提交窗口就地打开时，在主窗口点选其他历史提交会把该窗口的基线视图换成普通提交详情。现在累计视图存在期间忽略其他窗口发来的提交选择，基线保持锁定。修复见本条所在提交。
- [x] 工作区的暂存、未暂存和合并列表复用面板布局，提交详情的变更、文件树和累计差异复用文件浏览布局，工作区、提交详情和文件历史复用文本差异的行渲染。暂存与未暂存列表各自滚动，提交详情与独立累计差异窗口各自选中文件。实现见本条所在提交 `refactor: 复用文件列表与文本差异布局`。回归见 `e2e/pane-layout.spec.ts` 的 `commit detail and the cumulative diff keep independent previews`、`swapped status panes keep their own actions and lists`，以及 `e2e/theme-panels.spec.ts`、`e2e/wrapped-diff.spec.ts` 的三套主题用例。

- [x] 累计差异改为独立窗口：从提交右键打开时不再占用提交详情面板，主窗口保留「提交 / 变更 / 文件树」页签，两个面板可同时存在。独立窗口有自己的大小和位置记忆（`baseline-window.json`），标题栏和 `←`、`Ctrl+D` 都会关闭窗口；同时补齐该窗口所需的只读命令权限。实现见本条所在提交 `feat: 累计差异改为独立窗口`。回归见 `e2e/pane-layout.spec.ts` 的 `the cumulative diff opens in its own window and leaves the detail tabs`、`the cumulative diff window keeps its own bar and no detail tabs`，`cumulative_diff_window_can_read_the_baseline`，以及三套主题的 `theme panel baseline window`。

- [x] 累计差异里清空文件过滤后，选中的文件会随着目录折叠从列表里消失，或在长列表里滚出视野。现在关闭过滤时展开它所在的目录，并把选中的文件滚动到可见位置。修复见本条所在提交 `fix: 清空累计差异文件过滤后保持选中文件可见`。回归见 `e2e/lab.spec.ts` 的 `clearing the file filter keeps the selected file in the cumulative diff`。

- [x] 累计差异从主窗口在独立窗口打开时保留基线视图：新窗口带上基线提交并直接进入累计差异，不再回落到普通提交详情；独立窗口已存在时也会切过去。累计差异面板新增文件筛选：可剔除 `.fakeignore` 中的文件，按文件后缀多选过滤，筛选按仓库记在本机，支持一键清除。实现见本条所在提交 `feat: 累计差异支持独立窗口与文件筛选`。回归见 `e2e/pane-layout.spec.ts` 的 `floating the detail from the cumulative diff keeps the baseline`、`the cumulative diff filters by extension, remembers and clears it`、`the cumulative diff can drop fakeignored files`，`baseline_can_hide_fakeignored_files`，以及三套主题的 `theme panel baseline filter`。

- [x] 提交列表独立成窗口后，点击侧栏的分支筛选、「仅勾选分支」、清除筛选、文件历史或工作树历史，列表窗口仍停留在原来的历史。现在主窗口把这些筛选即时同步到提交列表窗口，并按新范围重新读取。实现见本条所在提交 `fix: 同步独立提交列表的分支筛选`。回归见 `e2e/branch-filter-memory.spec.ts` 的 `the detached commit list receives every branch filter change`。

- [x] 侧栏和「管理工作树」列表把主工作树留在首位，其余检出按最近 Git 活动（HEAD、索引和检出目录的修改时间）从新到旧排列，缺失的检出排在最后。实现见本条所在提交 `feat: 按最近活动排序工作树`。回归见 `worktree_list_orders_linked_checkouts_by_latest_activity`。

- [x] 提交历史右键新增「查看后续累计差异」：以所选提交为基线，把后续提交、已暂存、未暂存和未跟踪文件合并成净差异，复用提交详情「变更」页；右键文件可切换到该文件的后续提交列表，逐条查看每次提交的 diff，并随工作区实时刷新。实现见本条所在提交 `feat: 增加基线累计差异面板`。回归见 `crates/git/tests/baseline.rs`、`e2e/baseline.spec.ts`，以及三套主题的 `theme panel baseline diff` 和 `scene history-baseline*`。逐文件详情按当前路径查询提交，重命名前的历史暂不回溯。

- [x] 提交列表标题栏和提交详情标签栏各有一个独立窗口按钮：在真正的独立窗口中打开，可自由移动、调整大小，窗口位置、尺寸和最大化状态记在本机；`Ctrl+D` 也能切换。标题栏关闭窗口、点「还原面板」，或选「重置布局」都会收回；切换到「本地更改」时自动收回。独立窗口和主窗口的提交选择双向同步。文件历史、文件内容窗口也改用同一份窗口位置记忆。实现见本条所在提交 `feat: 提交列表和提交详情改为独立窗口并记住窗口位置`。回归见 `e2e/pane-layout.spec.ts` 的 `the commit list and detail open in their own windows and dock back`、`Ctrl+D toggles the detached window and reset layout docks it`，以及 `e2e/scenes.spec.ts`、`e2e/theme-panels.spec.ts` 中的 `pane-window-history`、`pane-window-detail` 场景，覆盖三套主题。

- [x] 帮助菜单新增「反馈」：先查看 GitHub Issues，确认没有重复后再新建；「一键反馈」自动填入版本、系统、Git、本次会话的卡顿统计，以及最近的慢命令和告警日志，并按预填 URL 的长度上限删减，完整日志路径写在正文里；「复制诊断信息」保留用于整份日志。实现见本条所在提交。回归见 `e2e/lab.spec.ts` 的 `feedback dialog opens the issue list and a prefilled report` 和三套主题的 `theme panel feedback`。

- [x] 暂存文件超过 40 个或路径总长超过 4000 字节时，提交大小统计会给 `git ls-files` 传 `--pathspec-from-file`，但该命令不支持这个选项，每次暂存都会失败。改为按参数长度分批传入路径。错误日志写入超出 localStorage 配额时不再抛出未处理异常，按 200/50/10/1 条逐级回退。修复见本条所在提交。回归见 `staged_sizes_cover_selections_past_the_command_line_batch`。

- [x] 切换项目再切回原项目时，提交详情「变更」页一直显示「正在读取…」，所选提交的文件差异不再加载；同时清掉上一个项目遗留的补丁和文件树缓存。修复见本条所在提交 `fix: 切换项目后重新加载提交文件差异`。回归见 `e2e/lab.spec.ts` 的 `switching back to a repository reloads its selected commit file`。

- [x] 在 Cursor 中打开文件时带上所在项目目录并定位到文件和行：项目已在 Cursor 打开时复用该窗口，未打开时打开项目窗口。右键菜单另提供「独立窗口」选项，沿用临时编辑器配置另开窗口。修复见提交 `fix: 在 Cursor 中按项目打开文件并复用窗口` 和 `feat: 为 Cursor 提供两种打开方式`。回归见 `cursor_file_open_targets_the_project_window` 和 `cursor_file_open_can_use_a_separate_window`。

- [x] 历史页的侧栏、提交列表和提交详情各加一个最大化按钮，再次点击或 `Ctrl+M` 恢复；提交详情记住上次选择的「提交 / 变更 / 文件树」页签，重新打开程序后保持；外观菜单新增「重置布局」，一键恢复各面板默认大小。实现见本条所在提交 `feat: 支持区域最大化、布局重置和记住详情页签`。回归见 `e2e/pane-layout.spec.ts`，以及 `e2e/scenes.spec.ts`、`e2e/theme-panels.spec.ts` 中的 `pane-max-*`、`commit-tab-sticky`、`appearance-menu` 场景，覆盖三套主题。

- [x] 提交详情「变更」页签的 diff 在滚动后只渲染到初始视口附近的行，新增长文件的下半部分显示为空白。修复见本条所在提交 `fix: 修复提交变更页 diff 滚动后不再渲染后续行`。回归见 `e2e/lab.spec.ts` 的 `commit changes diff renders every row while scrolling` 和 `e2e/theme-panels.spec.ts` 的 `theme panel commit changes`，覆盖三套主题。

- [x] 变更、提交详情和文件历史中的 Excel 和 OpenDocument 表格改为按单元格比较，并排标出新增、删除和修改的单元格；支持工作表切换、上一处 / 下一处变更、单元格详情、文件视图和大表格按需渲染。实现见本条所在提交 `feat: 支持 Excel 表格差异预览`。回归见 `excel_diff_pairs_rows_around_an_inserted_column`、`excel_diff_reads_index_and_worktree_sides`、`excel_diff_reports_inserted_and_deleted_sheets` 及 `e2e/excel-diff.spec.ts`，覆盖三套主题。

- [x] `publish.bat` 新增第 9 项本机快速试用：用 `profile local`（release 优化级别、无 fat LTO、增量编译）构建 `target\local\awegit.exe`，跳过 MSI/NSIS 打包和 WebView2 引导程序，直接替换本机安装的 exe；第 8 项保持完整打包。改界面或少量 Rust 后重编约 45–52 秒（首次约 3 分 30 秒），原先 release 重编仅 cargo 就要 6 分 39 秒、打包再加 101 秒。实现见本条所在提交 `perf: 新增本机快速试用构建`。验证：`package-windows.ps1 -Local` 构建成功且 `cargo:dev=false`；本机替换因 AweGit 正在运行未执行。

- [x] Windows 删除工作树时，Git 遇到长路径可能移除登记并留下磁盘文件。删除前的检查和删除命令均临时启用 Git 长路径支持。修复见本条所在提交 `fix: 修复 Windows 工作树长路径删除`。回归见 `worktree_remove_reviews_and_deletes_windows_long_paths` 及 `e2e/worktrees.spec.ts` 的三主题删除用例。

- [x] 「高级 → 配置文件」可复制完整路径。侧栏用对号和粗体标出当前本地分支的远程上游，切换分支时同步更新。实现见本条所在提交 `feat: 支持复制配置路径并突出当前上游分支`。回归见 `e2e/preferences.spec.ts` 的 `settings file card copies the full path` 和 `e2e/branch-actions.spec.ts` 的 `sidebar branch status labels are opt-in and remember the preference`，覆盖三套主题。

- [x] 工作树侧栏和管理窗口的右键「终端」菜单列出默认终端及已启用且检测到的 CLI，从所选工作树目录启动。实现见本条所在提交 `feat: 为工作树右键补上终端二级菜单`。回归见 `e2e/worktrees.spec.ts` 的 `worktree terminal menu launches in the selected checkout`，覆盖三套主题。

- [x] 侧栏的分支状态和远程默认分支标签可在「偏好设置 → 工作区 → 扫描与显示」中开启，默认关闭。实现见本条所在提交 `feat: 为侧栏分支标签添加显示开关`。回归见 `branch_status_labels_default_off_and_preserve_an_explicit_choice` 和 `e2e/branch-actions.spec.ts` 的 `sidebar branch status labels are opt-in and remember the preference`，覆盖三套主题。

- [x] 内置文本合并对照 Fork 增加上下分栏和三列布局、逐行及整块选择、冲突总览和就地编辑。三栏按 Git 合并段同步滚动，长文件只挂载视口附近的行。实现见本条所在提交 `feat: 按 Fork 重做内置文本合并面板`。回归见 `combined merge context preserves branch line numbers and automatic changes`、`merge layouts support line picks, resizing and edited drafts` 及 `one huge merge hunk stays virtual while scrolling, selecting and previewing`。

- [x] 工作树侧栏显示当前检出、文件改动、进行中的操作和提交纳入状态。以主工作树的 HEAD 为基准，区分同一提交、已合并、全部或部分拣选和待纳入数量。只扫描可见的关联工作树，复用当前检出的文件状态，按提交对缓存比较结果。分歧超过 256 个提交时保留祖先判定，等效补丁显示待核验。实现见本条所在提交 `feat: 丰富工作树状态并按需刷新`。回归见 `worktree_checkout_status_separates_changes_conflicts_and_operation`、`worktree_integration_distinguishes_picked_patches_from_reachable_commits` 和 `e2e/worktrees.spec.ts` 的 `worktree sidebar` 用例。

- [x] 提交图按 Fork 绘制泳道交叉、汇合与合并节点，默认展开。支持单个和批量折叠，长历史按帧续算并复用已布局的行。实现见本条所在提交 `feat: 按 Fork 绘制提交图并默认展开合并`。回归见 `e2e/history-regressions.spec.ts` 的 `history graph` 和 `history fold` 用例，覆盖三套主题。

- [x] 侧栏按 Git 上游配置显示本地与远程分支的同步关系，远程默认分支标在远程名称旁。修复见本条所在提交 `fix: 明确侧栏分支同步与远程默认分支`。回归见 `e2e/branch-actions.spec.ts` 的 `sidebar branch status labels are opt-in and remember the preference`。

- [x] 补齐桌面工作树状态命令的权限，侧栏显示主检出和关联工作树的「干净」或「未提交改动」。修复见本条所在提交 `fix: 修复桌面侧栏工作树状态未显示`。回归见 `command_acl::main_window_can_invoke_registered_commands`、`command_acl::worktree_statuses_is_only_allowed_in_local_workspace_windows` 和 `e2e/worktrees.spec.ts` 的 `worktree sidebar shows file status for each checkout`。

- [x] Windows 的 AI 合并和 AI 解决冲突为 Codex.exe 和 Cursor.exe 预填仓库及提示词。Cursor 使用有代码树的 IDE 窗口。AI 解决冲突从提示词预览直接交给 Agent。修复见本条所在提交 `fix: 修复桌面 Agent 交接与工作树状态提示`。回归见 `windows_codex_desktop_opens_a_draft_in_the_selected_checkout`、`windows_cursor_opens_an_ide_workspace_and_prefills_a_draft` 和 `e2e/conflict-agent.spec.ts`。

- [x] 集成设置为每个 Agent 桌面端和 CLI 保存独立启用状态。右键菜单及 AI 工具选择仅显示已启用且检测到的条目。修复见本条所在提交 `fix: 修复桌面 Agent 交接与工作树状态提示`。回归见 `agent_profile_switches_round_trip_without_losing_detection` 和 `e2e/tool-detection.spec.ts` 的 `Agent switches persist and hide only disabled profiles`，覆盖三套主题。

- [x] 侧栏工作树逐项标记「干净」或「未提交改动」，包括外部新增文件和暂存修改。修复见本条所在提交 `fix: 修复桌面 Agent 交接与工作树状态提示`。回归见 `e2e/worktrees.spec.ts` 的 `worktree sidebar shows file status for each checkout`，覆盖三套主题。

- [x] 「最近工作区」固定在首位，自建工作区可用上下箭头或拖动排序，重启后恢复顺序，工作区切换菜单同步显示。实现见本条所在提交 `feat: 支持工作区箭头和拖动排序`。回归见 `workspace_reorder_keeps_concurrent_edits_and_membership` 和 `e2e/workspace-order.spec.ts` 的 `workspace order supports arrows and dragging and saves the result`，覆盖三套主题。

- [x] AI 合并和 AI 解决冲突使用「Agent 桌面」和「终端 CLI」页签，各自记住上次选中的页签及每个页签的工具。实现见本条所在提交 `feat: AI 合并与冲突解决记住 Agent 页签和选项`。回归见 `e2e/ai-merge.spec.ts` 的 `agent tabs remember each dialog's choices`，覆盖三套主题。

- [x] Windows 下 Grok CLI 通过显式 `cmd.exe` 启动交互会话，Cursor.exe 启动时打开目标工作区，提示词通过剪贴板交接。Debug 版的 AI 合并和 AI 解决冲突支持用「你好」测试全部已检测到的 Agent。修复见本条所在提交 `fix: 修复 Grok 和 Cursor 启动并添加 Debug 测试按钮`。回归见 `windows_grok_cmd_preserves_positional_prompts`、`windows_cursor_opens_the_repo_and_honors_explicit_prompt_args` 和 `e2e/agent-launch-test.spec.ts`。

- [x] Debug 版两个 AI 面板的 Agent 启动测试为每个程序新建仓库外的临时目录，隔离对测试目录的写入。修复见本条所在提交 `fix: 在临时目录测试 Agent 启动`。回归见 `agent_launch_test_keeps_cli_and_desktop_writes_outside_the_checkout` 和 `e2e/agent-launch-test.spec.ts`。

- [x] AI 合并可切换中英文提示词，保留各选项的草稿及自定义模板。Windows 下 Codex 解决冲突时只收到一个提示词参数。修复见本条所在提交 `fix: 修复 Codex 冲突启动并支持切换 AI 合并提示词语言`。回归见 `windows_conflict_launch_passes_a_single_codex_prompt`、`e2e/ai-merge.spec.ts` 的提示词与启动用例及 `e2e/ai-agent-volume.spec.ts` 的 `AI merge handles 12,000 refs and holds launch for the full prompt`。

- [x] 修复 Windows CLI 的多行提示词和桌面 EXE 的文件交接，超长任务通过完整的 Markdown 文件路径交给 Agent。压测并修复 AI 合并、AI 解决冲突的卡顿和紧凑窗口布局，以及滚动时的差异块操作。修复见本条所在提交 `fix: 修复 AI 提示词交接并优化大数据面板`。回归见 `windows_agent_launch_preserves_multiline_prompts`、`write_conflict_brief_works_when_awegit_is_a_file`、`e2e/ai-agent-volume.spec.ts` 及 `e2e/lab.spec.ts` 的 `floating hunk actions stay inside the pane while scrolling`。 [全量复验](dev-docs/ui-audit.md#2026-11-27-全量界面与-ai-交接复验对照-6481ebc7)。

- [x] 合并提交连到已有分支泳道时，补画该泳道穿过这一行的竖线，修掉提交图上下断线。实现见本条所在提交 `fix: 提交图在已有泳道上合入时补画竖线`。回归见 `e2e/history-regressions.spec.ts` 的 `history graph draws a reused branch lane through the merge row`。

- [x] Agent 桌面和终端 CLI 可以为同一个程序保存多个启动条目，分别指定参数、接口地址环境变量和密钥引用。集成设置直接显示检测到的路径。实现见本条所在提交 `feat: 支持 Agent 独立启动配置并显示实际路径`。回归见 `desktop_profiles_launch_the_same_program_with_independent_environment_and_arguments` 和 `e2e/tool-detection.spec.ts` 的 `independent agent profiles show actual paths and launch with their own settings`，覆盖三套主题。

- [x] 右键本地分支、远程分支或工作树可以选择 AI 合并。确认框显示提示词以及源分支和目标分支，均可修改，然后启动已检测到的 Agent 桌面或终端 CLI 来解决合并；桌面应用把提示词放到剪贴板。实现见本条所在提交。回归见 `prompt_file_flag_is_message_file_for_aider` 及 `e2e/ai-merge.spec.ts`，覆盖三套主题。

- [x] 变更栏在冲突时提供带动画的 AI 解决按钮和二级确认；按内容、增删、双方新增、重命名、二进制、子模块等类型派发任务；提示词写入仓库 Git 目录的 awegit/conflict-agent.md，再打开所选 CLI 或桌面程序。实现见本条所在提交 `feat: 分支菜单增加 AI 合并，冲突可交给 Agent 按类型解决`。回归见 `conflict_agent_plan_sorts_content_delete_add_and_binary`、`conflict_launch_keeps_the_prompt_out_of_the_shell` 及 `e2e/conflict-agent.spec.ts`，覆盖三套主题。

- [x] 打开已经不存在的仓库时卸掉该路径，错误文案不再带上 `: missing`，工作区菜单在错误页仍可切换。克隆、打开、新建仓库移到单独的「文件」菜单。终端 CLI 补上 CC Switch 的 OpenClaw、Hermes、Pi、MiniMax Code、DeepSeek Harness、Antigravity CLI、Oh My Pi，并把 Grok、Kimi、Copilot 的显示名对齐；设置 schema 升到 3，只给非空列表补一次，清空后的列表保持空白。实现见本条所在提交 `fix: 缺失仓库可切换工作区，文件菜单独立，并补上主流 CLI`。回归见 `settings_schema_3_adds_ccswitch_clis_once_and_keeps_an_empty_list` 及 `e2e/missing-workspace.spec.ts`，覆盖三套主题。

- [x] 项目标签和工作树右键增加 AgentGUI，只列出偏好设置里检测到的 Agent 桌面，并用仓库目录打开。实现见本条所在提交 `feat: 项目菜单接入已检测到的 Agent 桌面`。回归见 `agent_desktop_urls_encode_query_paths_and_keep_file_slashes`、`agent_desktop_detection_keeps_a_real_handler_and_drops_an_empty_protocol`、`settings_missing_agent_desktops_use_presets_without_a_schema_bump` 及 `e2e/tool-detection.spec.ts` 的 AgentGUI 用例，覆盖三套主题。

- [x] 侧栏可编辑远端 Fetch 和 Push refspec。历史可导出单提交或包含首尾的提交范围。仓库菜单可从文件或粘贴文本导入补丁，应用到工作区和索引，或按邮件补丁重建提交。推送可多选分支或标签，并为选定分支设置上游。实现见本条所在提交 `feat: 支持远端 refspec、补丁导入导出和批量推送`。回归见 `crates/git/tests/refspecs_and_patches.rs`、`e2e/refspecs-and-patches.spec.ts` 和 `e2e/patch-preview.spec.ts`。

- [x] 等待 AI 生成时禁用生成入口，普通工作区刷新后仍会填入提交说明，暂存内容变化时提示重新生成。偏好设置支持低、中等、高推理强度，默认中等。修复见本条所在提交 `fix: 修复 AI 提交说明回填并配置推理强度`。回归见 `e2e/ai-commit-message.spec.ts`、`ai_reasoning_effort_defaults_to_medium_and_round_trips`、`suggestion_sends_selected_effort_to_the_responses_endpoint`、`suggestion_retries_if_the_endpoint_rejects_reasoning_effort` 和 `suggestion_rejects_a_diff_that_changed_while_the_model_was_replying`。

- [x] 切回大仓库先发布可操作的缓存，有完整路径批次时先刷新这些行，再全仓核对。暂存完成后保留用户在等待期间重新选中的文件。Fetch 只新增无关引用时复用当前分支的历史行。普通 Push 联系真实远端，推送和「推到其他分支」支持自定义目标。修复见本条所在提交 `perf: 优化工作区刷新并完善推送目标`。回归见 `worktree_rules_and_large_batches_request_full_status`、`push_checks_the_live_remote_when_a_tracking_ref_matches`、`push_with_no_new_commit_reports_an_unreachable_remote`、`push_ref_can_address_a_full_remote_ref`，以及 `e2e/status-switch.spec.ts`、`e2e/stage-queue.spec.ts`、`e2e/operation-performance.spec.ts`、`e2e/sync-toolbar.spec.ts` 的相关三主题用例。 [分项实测](dev-docs/fork-client-comparison.md#2026-11-27-状态刷新与自定义推送复测对照-b5510493)。

- [x] 首次访问仓库先画可选中的提交行，稍后补推送状态。标签保留嵌套名和日期顺序，同名分支与标签按完整引用定位。已获取上游的普通快进拉取直接保留无交集的本地改动。推拉进度按任务发布，及时显示传输结束及后续核验。进度条使用纯色填充，减少 WebView2 长帧。本条所在提交 `perf: 加速仓库首屏与推拉流程`。回归见 `deferred_remote_marks_match_the_complete_history`、`tags_use_their_own_names_and_annotated_checkout_peels_to_the_commit`、`previously_fetched_fast_forward_keeps_disjoint_staged_and_unstaged_edits`、`sends_transfer_completion_before_git_closes_stderr`、`e2e/status-switch.spec.ts` 和 `e2e/operation-progress.spec.ts`。 [桌面复测](dev-docs/fork-client-comparison.md#2026-11-27-awegit-移植复测对照-6971d2a4)。

- [x] 大仓库打开时先显示可操作侧栏，历史与工作区扫描、标签排序并行。复用引用和可达数据，减少读取提交差异时的 Git 调用。修复切换后迟到的读取、已删除上游、无 HEAD 的仓库搜索，以及引用未加载时的提交签署。本条所在提交 `perf: 加快大仓库打开和历史读取`。回归见 `e2e/status-switch.spec.ts`、`e2e/performance-refresh.spec.ts`、`current_history_uses_existing_visible_upstream`、`remote_inventory_preserves_names_and_local_urls_with_spaces`、`repository_search_can_read_other_branches_with_an_unborn_head` 和 `queued_commit_resolves_repository_sign_off_when_the_choice_is_omitted`。

- [x] 删除工作树时默认勾选同时删除对应的本地分支，取消勾选可保留分支。实现见本条所在提交 `feat: 删除工作树时可同时删除本地分支`。回归见 `worktree_remove_deletes_only_the_reviewed_branch`、`worktree_remove_reports_a_branch_deletion_failure` 及 `e2e/worktrees.spec.ts` 的工作树删除用例，覆盖三套主题。

- [x] 设置文件损坏且没有可用备份时，之前会直接报错并停在错误页。现在把损坏文件另存为 `settings.json.corrupt-<时间戳>`，用默认设置启动，系统凭据库里的 token 继续保留；`.bak` 可用时仍优先恢复，`.bak` 属于更新版本或读取失败时仍不覆盖。界面提示区分“已从备份恢复”和“已重置为默认设置”。设置 schema 同时升到 2：旧正式版读到 dev 写入的新格式会提示“由更新的版本写入”并保持文件不变，不再误判为损坏。修复见 `3f75883c` 及本条所在提交 `fix: 设置 schema 升到 2 避免误判损坏`。回归见 `settings_corrupt_file_without_a_backup_is_kept_and_defaults_are_written`、`settings_corrupt_file_and_corrupt_backup_fall_back_to_defaults`、`settings_corrupt_file_does_not_replace_a_newer_backup`、`settings_old_terminal_clis_migrate_to_presets_at_the_new_schema` 及 `e2e/lab.spec.ts` 的 `damaged settings use the recovery banner`。

- [x] 顶栏「活动」打开的命令记录面板和仓库管理器在点击内部按钮时被透明关闭层拦截，面板随即关闭，复制按钮无法使用。关闭层改回位于弹出面板之下，菜单关闭层仍保持在对话框之上。本条所在提交 `fix: 修复活动面板点击即关闭`。回归见 `e2e/lab.spec.ts` 的 `command log stays open while its buttons are clicked`、`repo picker stays open while it is clicked`，覆盖三套主题。

- [x] 子模块暂存、取消暂存和外部提交会刷新指针状态，差异按子模块实际改动统计文件。Fetch 复查远端提交，并显示目标分支、完整 SHA、冲突阶段和 Git 错误。推送校验提交历史中的子模块指针。修复见本条所在提交 `fix: 修复子模块状态刷新并完善远端诊断`。回归见 `submodule_remote_status_tracks_merge_without_moving_pins_or_using_cached_refs`、`submodule_squash_keeps_old_sha_outside_target_and_checks_unpublished_history`、`submodule_status_keeps_dirty_counts_separate_and_reports_index_conflict_stages`、`submodule_gitdir_fetch_head_is_metadata_not_a_worktree_path` 及 `e2e/lab.spec.ts` 的子模块用例，覆盖三套主题。

- [x] 在管理工作树等弹窗里右键工作树时，菜单被对话框遮罩盖住，只在窗口底部露出一截。菜单层改为位于对话框之上、确认框之下，点遮罩关闭菜单。本条所在提交 `fix: 修复弹窗内右键菜单被对话框遮罩盖住`。回归见 `e2e/worktrees.spec.ts` 的 `worktree dialog context menu stays above the dialog`，覆盖三套主题。

- [x] 未暂存列表的单文件和批量丢弃从索引恢复工作区，保留已暂存版本。加深已暂存、未暂存两栏的选中文件和目录背景，当前预览行的高亮更明显。修复见本条所在提交 `fix: 丢弃未暂存时保留暂存版本并加深选中背景`。回归见 `discard_unstaged_restores_only_the_worktree`、`discard_unstaged_uses_index_gitlink`、`queued_discard_preserves_later_disk_and_index_changes` 及 `e2e/common-operations.spec.ts` 的 `discard unstaged restores the index and highlights selections`，覆盖三套主题。

- [x] 打开或从下拉列表切换到含跨平台子模块文件名的仓库时，状态读取回退到只读的 Git 命令，保留子模块和普通文件的改动。修复提交 `fix: 修复子模块路径导致的仓库打开失败`。回归见 `status_reads_a_submodule_with_windows_incompatible_tree_paths` 和 `e2e/status-switch.spec.ts`。

- [x] Fetch 等待远端时可以切换修改文件并加载差异，Fetch 完成时保留正在读取的预览。本条所在提交 `fix: Fetch 期间并行加载文件差异`。回归见 `file_diff_waits_for_a_queued_index_write` 及 `e2e/operation-responsiveness.spec.ts` 的 `file diffs update while fetch waits for the remote`。

- [x] 工作树右键直接合并到主工作树当前分支，并按规范化路径复用标签页。本条所在提交 `feat: 新增工作树一键合并并修复重复标签页`。回归见 `worktree_merge_preserves_local_changes_and_is_repeatable`、`worktree_merge_rejects_dirty_missing_and_changed_checkouts`、`worktree_merge_conflict_can_abort_and_restore_main_changes` 及 `e2e/worktrees.spec.ts`。

- [x] 关联工作树的项目标签显示独立徽标，空间不足时缩为 `WT`。实现提交 `feat: 为工作树项目标签添加徽标`。回归见 `e2e/worktrees.spec.ts` 的 `worktree tab badges` 和 `worktree creation, branch switching and removal`。

- [x] 管理工作树和删除确认以只读方式检查 Git 状态，消除了索引写入触发的循环刷新。修复提交 `fix: 修复工作树弹窗循环刷新`。回归见 `worktree_details_preserves_checkout_and_submodule_indexes` 和 `e2e/worktrees.spec.ts`。

- [x] 远程分支的检出入口会打开同名本地分支所在的工作树。裸仓库可从本地分支、远程分支、标签或提交的检出入口创建工作树。实现提交 `fix: 衔接远程分支与裸仓库的工作树检出`。回归见 `worktree_can_be_created_from_bare_repository` 和 `e2e/worktrees.spec.ts`。

- [x] 侧栏支持新建、切换和管理工作树。提交图标记各工作树的 HEAD，并支持独立历史和基准比较。删除前复核文件和游离提交，移动、修复、锁定及清理使用 Git 的工作树操作。实现提交 `feat: 完善工作树管理和提交比较`。回归见 `worktree_modes_history_and_shared_registry`、`worktree_remove_requires_current_review_and_preserves_branch`、`worktree_lock_move_repair_and_protected_prune`、`e2e/worktrees.spec.ts`。

- [x] 仓库状态、子模块工作区和子模块 Git 元数据变更会及时通知界面；切换回仓库会比较子模块指纹，checkout 完成后的分支等待标记会在引用快照到达后清除。修复提交：本条所在提交 `fix: 修复仓库状态刷新延迟`。回归：`watch_plan_tests::submodule_gitdir_fetch_head_is_metadata_not_a_worktree_path`、`fingerprint::tests::submodule_checkout_changes_move_the_fingerprint`、`e2e/status-switch.spec.ts`、`e2e/checkout.spec.ts`、`e2e/operation-scheduler.spec.ts`。

- [x] 全新安装第一次启动后，在首屏绘制完成时后台自动同步本机已登录账号、导入 Fork 设置、启用 AI 提交说明接口并开启 Killer 推送；只执行一次，不弹窗、不阻塞打开仓库，失败就跳过。回归：`missing_onboarding_counts_as_seen`、`e2e/first-run.spec.ts`。实现：本条所在提交 `feat: 新装首次启动后台自动准备本地设置并更新功能页`。

- [x] 切换仓库时全部提交不再停在「还没有提交」。历史和工作区同时读，状态刷新不会丢掉已经在读的提交列表；空列表在第一页到达前显示「正在读取…」。装上监听不再额外做一次全量扫描。回归：`cancelled_history_is_not_an_empty_repository`、`e2e/operation-scheduler.spec.ts` 的 `history is read while the same repository is still scanning status`、`e2e/performance-refresh.spec.ts` 的 `a status snapshot does not discard history for the open repository`、`e2e/lab.spec.ts` 的 `switching repositories clears the previous commit detail`。修复：本条所在提交 `fix: 切换仓库时立即读取全部提交`。

- [x] 丢弃子模块时，如果子模块已经停在父仓库记录的提交上，只在该子模块内重置索引和工作区，不再把它改成游离 HEAD；未跟踪文件仍保留，提交不同时仍切到父仓库记录的提交，reflog 留下正常的 checkout 记录。回归：`discard_dirty_submodule_keeps_its_branch`、`discard_paths_restores_submodule_and_regular_file_together`、`discard_submodule_restores_checkout_without_touching_other_submodules`。修复：本条所在提交 `fix: 丢弃子模块修改时不再无故切换 HEAD`。

- [x] `9fdf8a38`：冲突预览改为偏好设置 → 差异里的开关，默认关闭。关闭时不读取冲突全文，也不在面板里展开每一块；合并窗口不受影响。回归：`missing_conflict_preview_defaults_off_and_keeps_an_explicit_choice`，`e2e/conflict-preview-setting.spec.ts`。

- [x] `f4b00316`、`b5023ddf`：新增 Killer 推送开关。直接推送成功仍只执行一条 `git push`；被远程新提交拒绝或 `--force-with-lease` 过期时，自动拉取并重试一次；合并或变基冲突会中止并恢复自动贮藏，本地分支与工作区保持原样。开启时推送图标变为实心。回归：`killer_push.rs` 的 `killer_push_merges_remote_commits_then_pushes_once`、`killer_push_aborts_a_conflicting_merge_and_keeps_local_history`、`killer_push_aborts_a_conflicting_rebase_and_keeps_local_history`、`killer_push_restores_uncommitted_changes_after_a_conflicting_pull`、`killer_push_off_keeps_the_plain_rejection`、`killer_push_recovers_a_stale_force_with_lease`、`push_ref_killer_replaces_a_commit_push_with_the_integrated_branch`；`e2e/killer-push.spec.ts`。

- [x] `b6a6f53f`：工作区项目标签改用指针拖动，顺序随工作区保存；字号以界面字号为上限（放得下就用界面字号），放不下才按工作区逐级缩到 10px，仍放不下显示省略号。回归：`e2e/workspace-files.spec.ts` 的 `project tabs keep the dragged order in the workspace`、`project names shrink with the tab and ellipsize at the minimum`。

- [x] `d932b503`：全部提交搜索保留整表，匹配项用微光标出，上一个/下一个显示总数并滚到对应提交；Reveal in AweGit 滚到该提交。回归：`e2e/history-search.spec.ts`。

- [x] `258d5141`：入队校验按仓库隔离；暂存失败回读真实状态，撤销依赖失败结果的暂存请求。回归：`slow_admission_only_delays_its_own_repository`、`e2e/stage-queue.spec.ts` 的 `a failed write restores confirmed state, cancels dependent intents and allows retry`。
- [x] `296533fd`：写入保序，提交、丢弃、提交后推送核对原意图；增量回传任务变化，修复 Windows 文件占用提示。回归：`queued_discard_preserves_later_disk_and_index_changes`、`queued_commit_does_not_include_paths_staged_after_confirmation`、`dependent_push_uses_the_confirmed_commit_and_rejects_a_moved_head`、`task_deltas_bound_targets_and_omit_unchanged_entries`、`writes_name_the_process_and_explain_how_to_release_the_file`（正常 Windows 权限下单独通过）。

[队列约定](dev-docs/operation-responsiveness.md) · [性能记录](dev-docs/performance-plan.md) · [UI 与队列验收](dev-docs/ui-audit.md#2026-11-18-操作队列修复复验对照-bd9eba6e)。更早已完成事项见 Git 历史。
