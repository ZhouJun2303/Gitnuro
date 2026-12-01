# Fork 2.19 与 Gitnuro 设计与性能对比报告

> 当前项目基线：`claude/fork-design-perf-compare-0b357d`，HEAD `e1150581`（包名仍为 `com.jetpackduba.gitnuro`）。
> 对照实现：Fork 2.19 ILSpy 反编译源码 `D:\MyGit\REA_Test\Fork`，已有架构地图 `analysis/Fork-架构分析.md`。
> 方法：8 个子代理按维度并行通读两侧代码，主会话再对关键结论逐条抽检。文中的行号以当前基线为准，改动后会漂移，定位以函数名和代码片段为准。
> 注意：Fork 是反编译产物，存在 `goto IL_xxx`、空循环、被裁剪的方法等噪音；阈值、周期、命令清单等数字均已回查源码，但闭源 `biturbo.dll` 的内部算法只能按行为推断。

---

## 0. 一页结论

**Fork 真正领先的不是“用了原生库”，而是三条可迁移的设计原则：**

1. **按需物化**：历史只存轻量句柄、表头按可见 100 行加载、提交图逐行增量计算且车道上限 200、刷新只重算脏域。当前项目是“一次构造完整对象 + 全量预计算 + 整类刷新”。
2. **大输入防护**：Diff 有 1 MB / 100 KB 阈值、2048 字符压缩行检测和“仍然加载”回退；所有长命令可取消、有进度、有耗时告警。当前项目几乎没有这些边界。
3. **统一入口**：全仓历史搜索、Quick Launch、键盘优先、仓库索引/工作区，把“找东西”做成一等能力。

**当前项目并不落后，甚至在三处更现代：**

- Dagger 每标签子作用域 + `SupervisorJob`，关闭标签统一取消和清理；
- 纯 JVM/JGit，跨平台、无闭源 DLL、结果确定；
- 类型化状态（`DataState`/`Either`）、非阻塞通知、自定义主题 JSON、Rust `notify` 实时监听。

**最值得马上做的 8 件事（详见第 6 节）：**

| # | 事项 | 收益 | 工作量 |
|---|---|---|---|
| 1 | 修 Windows 草稿写盘触发整库刷新（路径分隔符比较） | 大仓库输入提交信息不再卡顿 | S |
| 2 | Diff 大文件/压缩行防护 + “仍然加载” | 防卡死/OOM | M |
| 3 | 日志刷新与 refs/status 解耦，翻页不重取 | 翻页/刷新成本显著下降 | S/M |
| 4 | 任务登记与真实取消 + 进度映射 | 长操作可中断、可见 | M |
| 5 | 提交行 `key` 改为 commit hash，横向滚动偏移改绘制阶段读取 | 减少整表重建和逐像素重组 | S |
| 6 | 语法高亮关键词改 `HashSet`，等长行走前后缀快路径 | CPU 峰值下降 | S |
| 7 | 会话/设置持久化统一为带 `schemaVersion` 的原子文件；去掉 `System.gc()` | 启动稳健、避免卡顿 | M |
| 8 | 错误分类映射（覆盖冲突/本地改动/index.lock） | 用户可操作 | S |

---

## 1. 总体对照

| 维度 | Fork | 当前项目 | 判断 |
|---|---|---|---|
| 提交历史/图 | 原生句柄、分页 10000、表头懒加载、图逐行、上限 200 车道 | 2000 个完整 `Commit`、全量建图、翻页复制整表 | **Fork 明显更优** |
| Diff | 阈值防护、原生解析/高亮、LFS/图片对比、滚动地图 | 无阈值、JGit 进程内、逐行 Compose、重复树遍历 | **Fork 明显更优** |
| 任务/并发 | JobQueue、任务级取消、进度、脏域刷新合并 | 无限 `launch`、取消是 TODO、刷新 fire-and-forget | **Fork 更优** |
| 刷新粒度 | `SubDomain` + 等值复用 + 视口 SHA 保持 | 9 类全量串行、每次成功都新 launch | **Fork 更优** |
| UI 列表 | WPF 虚拟化 + 固定行高 + 键盘导航 | `LazyColumn` 虚拟化，但单行成本高、无键盘导航 | Fork 略优 |
| 主题系统 | 259 个语义 token、运行时换字典、强类型 | 31 个扁平 token、组合期写全局 flow | **Fork 更成熟** |
| 应用外壳 | 仓库索引/工作区、单实例 CLI 转发、原子设置 | 最近列表、无双实例、DataStore+prefs 双轨 | **Fork 更完备** |
| Git 功能面 | 181 个命令；冲突解决栈、worktree、LFS 生命周期 | 106 个 Action；只检测冲突、worktree 仅取路径 | **Fork 覆盖更广** |
| 搜索导航 | 全仓搜索、Quick Launch、模糊评分、防抖取消 | 只搜已加载 2000 条、无快捷键、纯子串 | **Fork 明显更优** |
| 可移植性 | Windows/WPF + 闭源 DLL | 纯 JVM，多平台 | **当前更优** |
| 生命周期/DI | 静态单例 + code-behind | Dagger 子组件 + TabScope | **当前更优** |
| 状态与错误呈现 | modal 错误窗口为主 | 非阻塞通知 + 严重度分级 | **当前更优** |

---

## 2. 性能差距最大的五处

### 2.1 Windows 上输入提交信息触发整库刷新（已定位，P0）

**链路**

1. `StatusViewModelExtender.kt:333-352` 每次输入更新 `commitMessage`，1 秒防抖后持久化；
2. `PersistCommitMessageGitAction.kt:13-21` 写 `.git/COMMIT_EDITMSG`；
3. Rust 监听回调把事件路径原样转成字符串（`rs/src/lib.rs` 的 `get_event_paths`：`into_os_string().into_string()`），Windows 是 `C:\repo\.git\COMMIT_EDITMSG`；
4. `ObserveRepositoryToRefreshUseCase.kt:64-68` 用 `"$repositoryPath/${GitConstants.COMMIT_MSG}"` 比较。`repositoryPath` 来自 `OpenRepositoryGitAction.kt:47` 的 `repository.directory.absolutePath`，即 `.git` 目录，拼出来是 `C:\repo\.git/COMMIT_EDITMSG`（反斜杠 + 正斜杠混用），**永不相等**；
5. 于是 `:74` 判定“`.git` 有变化”，`:79` 执行 `refreshDataUseCase(DataToRefresh.ALL)`；`RefreshDataUseCase.kt:41-81` 重新拉取 9 类数据并重建日志。

Linux/macOS 两侧都是 `/`，比较成立并在 `:70-72` 直接返回，所以该问题**只在 Windows 复现**。`:50` 已有 “Does this filtering work properly on Windows?” 的 TODO。顺带 `.probe-` 过滤（`:54`）也用了正斜杠，同样在 Windows 失效。

**修法（S）**

- 用 `Path.of(repositoryPath, name)` 与 `Path.of(event.path)` 规范化后比较（Windows 的 `WindowsPath.equals` 大小写不敏感），或按文件名 `endsWith` 早退；
- 覆盖 `COMMIT_EDITMSG` / `MERGE_MSG` / `SQUASH_MSG`；
- 进一步按文件映射刷新域：`index`→`STATUS`、`refs/HEAD`→`BRANCHES/LOG`、`config`→`GIT_CONFIG`，不再一律 `ALL`。

### 2.2 提交历史与提交图

| 项目 | Fork | 当前 |
|---|---|---|
| 首批数据 | 原生 32 位句柄，`revisionPageSize = 10000`（`GetRevisionStorageGitCommand.cs:15`） | 2000 个完整 `Commit`（`GetLogUseCase.kt:15`） |
| 提交对象 | 句柄 + OID intern；标题/作者按可见行批量取（`RevisionsDataSource.cs:25,126,476-548`） | `JGitCommitMapper.kt:14-24` 一次读出 `fullMessage`、两个 Identity、父列表 |
| 表头缓存 | 100 行/页 + `LruCache(200)`（`RevisionsDataSource.cs:25,126`） | 无，整榜常驻 |
| 图计算 | 逐行推进，`_maxLineCount = 200`（`RevisionsDataSource.cs:134,737-807`） | 生成阶段为所有已加载提交预计算 lane/passing/merging/forking（`GraphLogGenerator.kt:52-68,137-176`），无上限 |
| 翻页 | 原生 `Extend` 追加 | `IncreaseLogCountUseCase.kt:21-28` 重新 RevWalk 后 `LinkedHashMap(pagination.data)` 复制整表（`GraphLogGenerator.kt:74-77`） |
| refs | `bt_get_references` 一次批量，`ReferencesBySha` O(1) 查行标签 | 每次日志生成都重取 branches/tags/remotes/stashes/status（`GetLogUseCase.kt:28-41`） |
| 刷新 | 脏域 + 视口/选中 SHA 保持 + 数据等值短路 | `Pagination.None` 重建，最多重算到当前 `maxCommitsToLoadLimit` |

**采纳建议**

- S：日志生成与 refs/status 解耦，翻页只追加、不重取（当前每次翻页多 5 次 Git 调用）；
- M：`Commit` 拆成“轻量索引 + 按需 header/正文”，列表只持 hash/parents；
- M：图车道改为可续算的逐行游标，加 200 上限，避免整表复制；
- L（暂不做）：Rust 侧原生提交存储。收益最大但成本也最高，等 S/M 做完再评估。

### 2.3 Diff 没有大输入防护

- Fork：`FileDiffControl.cs:52-62`，普通视图 `MaxDiffSize = 1,048,576`（1 MB），子视图 102,400（100 KB）；`PatchParser.cs:235-274` 任意行 ≥ 2048 字符即视为 minified；超限显示 “Changes are too large to display” + “Load Diff”（`FileDiffControl.cs:242-255`）。未跟踪文件还有 5 MB 前置拒绝。
- 当前：`EntryContent.TooLargeEntry` 存在但未使用（`EntryContent.kt:13`），界面仍是 `TODO()`（`DiffPane.kt:367-368`），**没有任何大小/行宽阈值**。

另外当前 Diff 链路有两处重复成本：

- `GetDiffEntryFromDiffTypeGitAction.kt:24-48` 先 `scan(oldTree,newTree)`，`GetDiffContentGitAction.kt:26-57` 再 `scan`，且 `RawFileManager` 两次 `RawText.load` 加载新旧整文件；Fork 只解析一次 patch 文本。
- 词级 diff 当前对每个 hunk 新建 Myers/DMP，且 `DiffMatch.kt` 的超时是**每块 1 秒**（`:26`），多 hunk 并发时总预算不可控（`FormatDiffGitAction.kt:92-106`）。Fork 只对等长行做“公共前缀 + 公共后缀”字符比较，O(n) 且近似（`PatchHighlighter.cs:138-168`）。

**采纳建议**

- M：在 `GetDiffUseCase`/`FormatDiffGitAction` 产出 `Hunk` 前，用原始内容大小 + 单行长度判定，返回 `DiffResult.TooLarge`，界面给“仍然加载”按钮；
- S：等长行先走前后缀快路径，仅差异段或超阈值才调 DMP；把超时改成全局预算；
- M：复用一次 `DiffEntry`/`FileHeader`，不再为上下文二次扫描和整文件加载；
- S：语法高亮关键词 `List.contains` 改 `HashSet`（SQL 高亮器约 460 个关键词，`SQLSyntaxHighlighter.kt`），并按可见行裁剪高亮范围。

### 2.4 刷新无范围化、无合并、无取消

- Fork：`RefreshRepositoryCommand.cs:32-117` 取消上一次刷新、只执行命中的 `SubDomain`、新旧数据相等则跳过 UI 刷新；`GetRepositoryStatusGitCommand.cs:12-22` 只重算变化文件。
- 当前：`UseCaseExecutor.kt` 在任务成功后调用 `refreshDataUseCase.get()(*dataToRefresh)`，而 `RefreshDataUseCase.invoke` 内部是 `scope.launch`——**fire-and-forget**，可与其他任务叠加；没有脏集合并、没有等值短路、没有取消。
- `DataToRefresh.ALL` 会串行重拉 branches/stashes/status/config/remotes/submodules/tags/repoState/log，而 `GetLogUseCase` 内部又重取 status/branches/tags/remotes/stashes，存在重复计算。

**采纳建议（M/L）**：Tab 级单一刷新 Job + conflation + 脏集；每个 `DataState` 更新前做值相等比较，相等则保留旧引用（Compose 可跳过重组）。

### 2.5 提交列表单行成本

- `Log.kt:561,875` 在每行的组合期读取 `horizontalScrollState.value` 并 `.offset(-horizontalScrollState.value.dp)`：横向滚动每个像素都会让所有可见行重组并重新布局；`value` 是 px，直接当 `.dp` 用还会在 density ≠ 1 时偏移错误。
- `Log.kt:577-583` 的 `items(key = commit.hash + lane + branches + tags)`：引用或 lane 一变就重建条目；分支/标签更新会触发可见行重建。
- Fork：固定行高（23/42）、引用数组在行模型里预计算、图元数据固定宽度，行模板不订阅滚动状态。

**修法**：`Modifier.offset { IntOffset(-scrollState.value, 0) }` 或 `graphicsLayer { translationX = -scrollState.value.toFloat() }`（布局/绘制阶段读取）；`key = commit.hash`；行模型预计算引用与搜索命中。

---

## 3. 设计上值得借鉴的部分

### 3.1 任务队列、取消与进度

- Fork：每标签一个 `JobQueue`；长任务用专用线程；`JobMonitor.Cancel()` 调用保存的取消动作，本地进程 `SendSigintSignal`，原生路径用 `bt_kill_process_cancellation_token`（`JobMonitor.cs:99-110`、`GitRequest.cs:249-252`）。
- 当前：`RepositoryTabViewModel.kt:228-230` 的 `cancelOngoingTask()` 是空实现（`// TODO Do something at some point?`）；`UseCaseExecutor.executeLaunch` 返回 `Job` 但从不登记；只有 clone/凭据等少数路径可中断。
- 进度：Fork 解析 `xx%` 更新 monitor；当前 push 只 `println`，UI 只有不确定进度条。

**采纳**：`UseCaseExecutor` 维护当前 Job 表，UI 取消时 `cancel()`，GitAction 里检查 `ensureActive`/`ProgressMonitor.isCancelled`（M）；JGit `ProgressMonitor` 映射到进度 `StateFlow`（S）。

### 3.2 搜索与导航

| 能力 | Fork | 当前 |
|---|---|---|
| 列表内搜索 | 子串高亮、匹配计数、F3/Shift+F3、无命中续页 | 已加载集合过滤、色条、上/下按钮 |
| 全仓历史搜索 | `git log --grep/--author/-G` + native `bt_search_commits`，全仓/当前分支 | **无**，只搜已加载约 2000 条（`RepositoryOpenViewModel.kt:823-851`） |
| 快速打开 | Ctrl+P，模糊搜命令/仓库/文件/分支/标签/远端/工作区 | 4 个硬编码动作的对话框，无快捷键 |
| 防抖/取消/流式 | 100 ms 防抖、取消旧 Job、流式结果、上限 1000、续页 | 每键全量重扫，无防抖/取消 |
| 模糊匹配 | 边界加权评分（斜杠/单词/大写/点） | 全部 `lowercaseContains` |
| 快捷键 | Ctrl+F/F3、Ctrl+B、Ctrl+Shift+2、Ctrl+2/0 等 | 搜索框只有 Enter |

**优先级**：先补快捷键 + 150 ms 防抖 + 取消旧查询（S）；再做全仓提交搜索导航页（M/L）；然后 Quick Launch（M）与模糊评分（S/M）。

### 3.3 主题 token 系统

- Fork：`colors.dark.xaml` **259 个**语义色 key，两套主题各 259；全项目 `DynamicResource` 约 **2081** 处；运行时替换 `MergedDictionaries`，`Theme.cs` 提供强类型属性（`Theme.Diff.AddedBrush` 等）。
- 当前：`ColorsScheme.kt` **31 个**属性，扁平命名；`Theme.kt:59` 在组合期写全局 `MutableStateFlow`（`appTheme.value = theme`），扩展属性再 `collectAsState()`；`AvatarImage.kt`、`DiffPane.kt` 仍有硬编码白色。

**采纳（M）**：改为 `CompositionLocal<ColorsScheme>`，按“表面/前景/边框/引用/差异/状态”分组补语义 token；保留自定义主题 JSON，但先修 `serialize` 写空串的问题（`ColorsScheme.kt:71-73`）。

### 3.4 应用外壳

- **仓库索引/工作区**：Fork `RepositoryManager` 支持扫描目录、深度、忽略、别名、颜色、最近打开（`RepositoryManager.cs:36-131`）；`Workspaces` 支持多组仓库。当前只有“最近打开路径列表”（`AppStateManager.kt:20-54`）。建议先做单工作区索引（M），多工作区后置（L）。
- **会话恢复容错**：Fork 逐仓库打开、失败跳过、全空回退仓库管理器；当前 `AppViewModel.kt:31-43` 直接 `Json.decodeFromString`，无 try/catch，损坏即启动失败。建议兜底 + 逐项恢复（S）。
- **设置持久化**：Fork 单文件原子写（temp + `MoveFileEx(WriteThrough)`，`FileHelper.cs:68-127`），缺键取默认，带迁移标志。当前是双轨：DataStore 存配置，`java.util.prefs` 存标签/最近仓库/栏宽（`DataStoreAppSettingsRepository.kt:173-219`），无版本号；窗口几何是 `FIXME`，永远返回 `MAXIMIZED`（`:210-218`）；关闭标签调用 `System.gc()`（`AppViewModel.kt:123`）。建议新 `SessionStore`：`schemaVersion` + 迁移表 + `Files.move(ATOMIC_MOVE)` + fsync（M），并删除 `System.gc()`（S）。
- **单实例/CLI 转发**：Fork 第二个进程通过命名管道把目录和参数交给首进程（`App.xaml.cs:383-415`）；当前只用首个参数当目录，无法复用已开窗口。建议用锁文件 + 本地 socket + 随机令牌（M），不要复制 Windows 命名管道。
- **自动 fetch**：Fork 启动 1 分钟后首跑、每 10 分钟一次、窗口激活顺延、按仓库去重（`AutomaticBackgroundFetchManager.cs:14-24`）。当前没有。建议 App 级协程调度器，默认关闭（S/M）。
- **更新检查**：Fork 每日检查、可关；当前每 5 分钟无休轮询 `latest.json`（`UpdatesRepository.kt:27-43`）。建议改每日 + 持久化上次检查时间（S）。

### 3.5 Git 命令层与功能缺口

Fork 是三层：`biturbo` 直读 + `git.exe` 执行 + 两种 spawn；当前几乎全部 JGit。**不建议整体迁移**，但以下缺口值得用“JGit 为主 + git CLI 兜底”补齐：

| 缺口 | Fork 证据 | 当前状态 | 建议 |
|---|---|---|---|
| 冲突解决 | `ResolveConflictGitCommand.cs`、`CheckoutUnmergedFileGitCommand.cs`、`GetConflictFileModificationsGitCommand.cs` | `MergeBranchGitAction.kt:35-44` 只返回 `hasConflicts` 布尔 | 先做选 ours/theirs/删除（M），再做 3-way 编辑器（L） |
| Worktree | `AddWorktreeGitCommand.cs`、`RemoveWorktreeGitCommand.cs`、`GetWorktreesGitCommand.cs` | 只有 `GetWorktreePathGitAction` | 封装 `git worktree`（S/M） |
| 交互式 rebase | `RebaseInteractiveGitCommand.cs` 用 `sequence.editor` + `--autosquash --update-refs` | `GetRebaseInteractiveStateGitAction.kt:16` 是 `TODO()`；continue/abort 不校验结果 | 修状态读取、结果校验，补 autosquash/update-refs（S/M） |
| LFS 生命周期 | `GitLfsFetch/Lock/Unlock/Prune/GetCachedFile*` | 只有 checkout 拉取与对象上传下载 | 补 fetch/lock/unlock/prune 与进度（M） |
| 错误分类 | `GitCommandError` 按 stderr 识别“改动会被覆盖/冲突/锁”，`index.lock` 重试 | `JGit.provide` 捕获一切成 `GenericError`（`JGit.kt:51-53`） | 补 `GitError` 子类与 stderr 映射（S） |

其他功能面差距（reflog、bisect、git-flow、patch 导出/应用、submodule move/URL 更新）可后置。

### 3.6 Diff 的 LFS/图片/词级 diff

- Fork 识别 LFS 指针、直接读本地缓存对象，支持并排/滑动/洋葱皮三种图片对比与像素 diff，原生 TGA 解码；当前仅 JGit smudge 后的静态/动图并排。
- Fork 词级 diff 用等长行前后缀，**这是设计取舍而非缺陷**：速度快但不等长块不标；当前 Myers+DMP 质量更好但更重。建议保留当前质量，只加“等长行快路径 + 全局预算”。
- Fork 有滚动条改动地图、并排滚动同步、每文件滚动位置缓存；当前只有原生滚动条，切文件不保留位置。建议加 hunk 位置覆盖层 + `LazyListState` 记忆（S–M）。

### 3.7 启动、缓存与观测

- Fork 每条 Git 请求包 `Benchmarker`，UI 线程 ≥200 ms、后台 ≥2000 ms 告警；当前无统一计时。建议在 `UseCaseExecutor`/关键 GitAction 外包 `measureTimedValue`（S）。
- Fork 原生调用可取消、零拷贝流式输出；当前 JGit 阻塞调用有的落在 `Dispatchers.Default`（如 `TabCoroutineScope.kt:8-10`），可能饿死协程。建议统一 `Dispatchers.IO` 或有界 git dispatcher（S）。
- 当前 `JGit.kt` 按路径缓存 `Git` 句柄，但 `cleanup(repositoryPath)` **全项目无调用者**；关闭标签后句柄与潜在的陈旧状态会一直保留。建议标签关闭时清理（S）。

---

## 4. 当前项目已经更好的地方（保留，不要为对齐 Fork 而改坏）

1. **每标签 Dagger 子组件 + `TabScope`**：关闭标签统一取消协程、关监听、清状态（`RepositoryTabViewModel.kt:208-213`），比 Fork 的静态单例 + code-behind 更可测、更不易泄漏。
2. **纯 JVM / JGit**：跨平台、无壳拼接、无 locale/编码问题、无闭源 DLL，构建分发简单。
3. **类型化状态与错误**：`DataState`/`Either` 让加载/失败路径显式；`TaskType` 粒度细（`TaskType.kt:3-78`），利于扩展与测试。
4. **非阻塞通知**：完成/失败进 snackbar 与严重度分级，比 Fork 每错弹 modal 体验好。
5. **Rust `notify` 实时监听**：500 ms 合并 + 临时文件过滤，比 Fork 的激活/定时轮询更即时——修好路径比较即可发挥。
6. **自定义主题 JSON、紧凑/宽松行高、UI 缩放**：Fork 没有。
7. **`LazyColumn` 虚拟化**：与 WPF 列表虚拟化持平，且更跨平台；`snapshotFlow`/`derivedStateOf` 的触底检测是 Compose 惯用写法。
8. **已有增量遍历框架**：翻页从车道前沿继续，不会每条从 HEAD 重走；只是对象过重。

---

## 5. 不建议照搬

- **整体迁移到 `biturbo.dll` / 59 个 P/Invoke / 181 个命令类**：与 JGit/Dagger 架构冲突，闭源不可维护，跨平台丢失。
- **WPF 专属机制**：`HWND` 钩子、`WindowChrome`、`WM_MOUSEHWHEEL`、`ClearTypeHint`、`GuidelineSet`、PerMonitor manifest，在 Skia/Compose 下无等价物。
- **静态 eager 单例与永不淘汰的静态缓存**：与 Dagger/Compose 生命周期不符。
- **`Sha` 五个 uint 手动位操作、手写 `Map/Reversed/SkipFirst`**：JVM 上属实现细节，用标准库。
- **`DispatcherTimer`**：改用 Flow `debounce` / 协程调度。
- **AskPass 外置进程的 IPC 模型**：JGit 进程内 `CredentialsProvider` 不需要它；但“按仓库/标签区分凭据请求”的思路值得借鉴（当前是全局单例状态，多标签并发有隐患）。
- **`NoUIAutomationListView` 关闭无障碍树**：不可接受。
- **把词级 diff 改成“仅等长行”**：那是 Fork 的性能取舍，不是质量目标。

---

## 6. 落地路线图

### P0：1–3 天，先止血（对应 AweGit 计划 4-P0）

| 事项 | 位置 | 工作量 |
|---|---|---|
| 修 Windows 路径比较，草稿不再触发 ALL | `ObserveRepositoryToRefreshUseCase.kt:64-79`、`rs/src/lib.rs` | S |
| 提交行 `key=hash`、横向滚动偏移改绘制阶段 | `Log.kt:577-583,875` | S |
| Diff 大小/行宽阈值 + “仍然加载” | `EntryContent.kt`、`DiffPane.kt:367`、`FormatDiffGitAction.kt` | M |
| 语法高亮关键词 `HashSet` + 等长行前后缀快路径 | `SQLSyntaxHighlighter.kt`、`TextDiffFromDiffLinesGitAction.kt` | S |
| 关键路径耗时观测（UI >200 ms / 后台 >2 s 打日志） | `UseCaseExecutor` | S |
| `cancelOngoingTask` 接入任务表（先让 clone/fetch/push 可取消） | `RepositoryTabViewModel.kt:228`、`UseCaseExecutor` | M |
| 关闭标签清理 JGit 句柄 | `JGit.kt:90` + `RepositoryTabViewModel.dispose` | S |

### P1：1–2 周，结构性改善（对应 4-P1、2e/2f）

| 事项 | 说明 | 工作量 |
|---|---|---|
| 日志与 refs/status 解耦 | 翻页只追加；refs 仅刷新时更新 | S/M |
| 刷新范围化 | 脏集合并 + 等值短路 + 单刷新 Job + 取消 | M |
| 提交头懒加载 | 轻量索引 + 可见 100 行批量 header + LRU | M |
| 图逐行增量 + 200 上限 | 去掉全量预计算与整表复制 | M |
| Diff 复用 DiffEntry、避免双次扫树/整文件加载 | 单文件 diff I/O 减半 | M |
| 会话/设置统一存储 | `schemaVersion` + 原子写 + 迁移；删除 `System.gc()` | M |
| 错误分类与 index.lock 重试 | 可操作错误提示 | S |
| 自动 fetch 调度 | 默认关闭、1/10 分钟、激活顺延 | S/M |
| 搜索快捷键 + 防抖 + 取消 | Ctrl+F/F3/Esc | S |
| 冲突选边（ours/theirs/删除） | `checkout-index --stage` | M |

### P2：后续功能，按 AweGit 计划分期

- 全仓提交搜索导航页（消息/作者/路径/内容，流式、可取消）——3a/搜索；
- Quick Launch + 模糊评分——3a；
- Worktree 管理、LFS fetch/lock/prune、交互式 rebase 正确性——3c/3d；
- 仓库索引/工作区——1d；
- 主题语义 token 重构、键盘导航、窄窗双行、滚动地图——2a/2c/2e/2f；
- 原生提交图/状态加速——仅在完成 P1 并对大仓库基准仍不达标时评估。

---

## 7. 核验记录

主会话逐条回查过以下结论（均为当前源码，非仅采信子代理）：

- 草稿刷新链路与 Windows 分隔符不匹配：`ObserveRepositoryToRefreshUseCase.kt:64-79`、`OpenRepositoryGitAction.kt:47`、`rs/src/lib.rs` 的 `get_event_paths`；
- 监听实际启用：`OpenRepositoryUseCase.kt:45`。子代理曾根据 `RepositoryOpenViewModel.kt:429` 的注释判断“监听被注释”，该注释是旧实现残留，**监听并未禁用**；
- 初始 2000 条、每次日志重取 5 类数据、提交对象含完整 message：`GetLogUseCase.kt:15,28-41`、`JGitCommitMapper.kt:14-24`；
- 图全量预计算、翻页复制整表：`GraphLogGenerator.kt:52-79,137-176`；
- 刷新串行整类、fire-and-forget：`RefreshDataUseCase.kt:41-81`、`UseCaseExecutor.kt`；
- 取消空实现：`RepositoryTabViewModel.kt:228-230`；
- 大 Diff 无防护：`EntryContent.kt:13`、`DiffPane.kt:367-368`；Fork 阈值 1 MB/100 KB、压缩行 2048 字符：`FileDiffControl.cs:52-62,242-255`、`PatchParser.cs:235-274`；
- 合并只返回布尔、rebase 状态 `TODO()`：`MergeBranchGitAction.kt:35-44`、`GetRebaseInteractiveStateGitAction.kt:16`；
- JGit 句柄缓存无清理调用：`JGit.kt`（`cleanup` 无调用者）；
- 设置双轨与窗口几何 FIXME：`DataStoreAppSettingsRepository.kt:173-219`；关闭标签 `System.gc()`：`AppViewModel.kt:123`；
- 主题：当前 31 个属性，Fork `colors.dark.xaml` 259 个 key、`DynamicResource` 约 2081 处；
- Fork 数字：`revisionPageSize=10000`、列表页 100、header LRU 200、图车道 200、自动 fetch 1/10 分钟、181 个命令类；当前 106 个 `I*GitAction`。

**反编译噪音提醒**：`RevisionsDataSource.Extend` 有空循环、`RevisionStorage.Validate` 无实际操作、`DragAndDropListView` 被简化，这些不代表上游真实逻辑；`biturbo` 内部算法不可见，只能按行为重写。

---

## 8. 关键文件索引

**当前项目**

- 刷新与监听：`domain/.../usecases/ObserveRepositoryToRefreshUseCase.kt`、`RefreshDataUseCase.kt`、`OpenRepositoryUseCase.kt`
- 日志/图：`domain/.../usecases/GetLogUseCase.kt`、`GraphLogGenerator.kt`、`data/.../mappers/JGitCommitMapper.kt`
- 任务：`domain/.../UseCaseExecutor.kt`、`app/.../viewmodels/RepositoryTabViewModel.kt`
- 列表：`app/.../ui/log/Log.kt`
- Diff：`app/.../ui/diff/DiffPane.kt`、`data/.../git/diff/*`、`app/.../ui/diff/syntax_highlighter/*`
- Git 层：`data/.../git/JGit.kt`、`data/.../git/**`
- 设置/外壳：`data/.../configuration/DataStoreAppSettingsRepository.kt`、`app/.../ui/AppViewModel.kt`
- 主题：`app/.../theme/Theme.kt`、`ColorsScheme.kt`

**Fork**

- 历史/图：`Fork/Git/Commands/GetRevisionStorageGitCommand.cs`、`Fork/UI/RevisionsDataSource.cs`、`Fork/Git/RevisionStorage.cs`
- Diff：`Fork/UI/Controls/FileDiffControl.cs`、`Fork/Git/Diff/Parsing/PatchParser.cs`、`Fork/Git/Diff/Presentation/PatchHighlighter.cs`
- 任务：`Fork/Jobs/JobQueue.cs`、`JobMonitor.cs`、`Fork/Git/Interaction/GitRequest.cs`
- 外壳：`Fork/App.xaml.cs`、`Fork/TabManager.cs`、`Fork/RepositoryManager.cs`、`Fork/Settings/ForkSettings.cs`
- 命令：`Fork/Git/Commands/*GitCommand.cs`（181 个）
- 搜索：`Fork/Git/Commands/RevisionSearchGitCommand.cs`、`Fork/FuzzySearch.cs`、`Fork/UI/QuickLaunch/*`
- 主题：`theme/styles/brushes/colors.dark.xaml`、`theme/generic.xaml`、`Fork/UI/Theme.cs`
