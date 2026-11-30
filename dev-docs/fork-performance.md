# Fork 2.19 的性能机制与耗时 · 2026-11-27

对照 AweGit `6971d2a4`。Fork 样本是 `D:\MyGit\REA_Test\Fork` 中的 Windows 2.19.0 反编译工程，使用 WPF、.NET Framework 4.7.2、Biturbo 和 PortableGit 2.50.1。安装版 `Fork.exe` 的 SHA-256 与 `rea-evidence/artifact.json` 一致，证据 ID 为 `ev_5b5d5fc62538a28f13db60919ae637093cadc1bf1221c4b3c20cfe939eeac2fe`。下文 Fork 路径相对于该目录，Biturbo 的结论来自托管调用和返回的数据。

窗口、标签、任务进度和逐功能分析见 [Fork 与 AweGit 功能及响应对照](fork-client-comparison.md)。

## Fork 的处理方式

### 打开、引用与历史

- **按当前视图决定读取顺序。** 启动时恢复标签，只对当前标签发起完整刷新。历史视图先读仓库资料，工作区视图先读文件状态。同一后台作业内顺序执行这两段，各自向 UI 发布。仓库资料先读取配置和引用，再并行读取历史、贮藏和子模块，最后补上游领先与落后数。首批历史因此仍受引用和这组资料读取的影响。`Fork/TabManager.cs:85`、`Fork/UI/Commands/RefreshRepositoryCommand.cs:16`、`Fork/Git/Commands/RefreshRepositoryDataGitCommand.cs:21`。
- **批量读引用及提交日期。** `bt_get_references` 返回引用和哈希。引用哈希不变时复用引用及日期，上游配置单独变化时也复用这部分数据。初次读取或引用变化时用 `bt_get_committer_times` 批读日期，领先与落后数按不同 SHA 对批量计算。非空引用会以约 20% 的概率再跑旧的 `for-each-ref` 校验，此分支也能在安装版程序集反编译中看到。校验落在资料刷新内，长尾占比待测。`Fork/Git/Commands/RefreshRepositoryReferencesGitCommand.cs:45`、`:166`、`Fork/Git/Commands/RefreshRepositoryDataGitCommand.cs:162`。
- **提交拓扑和展示字段分开读取。** `bt_read_commits` 每页最多 10,000 条 SHA 和父边，保留迭代器。默认初始目标 50,000 条，提交不足时提前结束，定位较深的选中项时可能继续读。视口靠近已加载尾部 5,000 行时请求下一页。标题、作者等字段以 100 行为一页加载，复用 200 项 LRU。续页仍合并已有拓扑数组并逐行通知界面，深跳会补算之前缺失的提交图行。`Fork/Git/Commands/GetRevisionStorageGitCommand.cs:10`、`Fork/Settings/ForkSettings.cs:1997`、`Fork/UI/RevisionsDataSource.cs:265`、`:470`、`Fork/Git/RevisionStorage.cs:107`。

### 工作区、暂存与远程操作

- **按数据范围刷新状态。** 普通工作区状态走 `git status --porcelain -z`。只失效已跟踪状态时用 `--untracked-files=no`，再与旧未跟踪列表合并。请求刷新后台标签脏标记时，默认检查距上次更新是否超过 60 秒，经 3 秒合并延迟后在一个任务内逐仓读取精简状态。Quick Fetch 完成后只失效引用和历史，普通提交会请求全量刷新。`Fork/Git/Commands/GetRepositoryStatusGitCommand.cs:12`、`Fork/UI/RepositoryStatusManager.cs:23`、`Fork/UI/Commands/QuickFetchCommand.cs:41`、`Fork/UI/Commands/CommitCommand.cs:132`。
- **写入和核验留在后台。** 普通暂存一次 `git add` 批量喂入 NUL 分隔路径，取消暂存按文件状态走一到两条写命令。符合条件的小批量用一次按路径的 `git status`，与旧列表合并后才发布。暂存新增、删除或未合并路径、累计参数长度超过 32,000 或局部读取失败时回到整仓刷新。`StageJob` 阻挡同视图重复暂存操作。通用 `JobQueue` 使用默认任务调度器启动作业，写入互斥取决于各具体入口。`Fork/Git/Commands/StageFileGitCommand.cs:21`、`Fork/Git/Commands/UnstageGitCommand.cs:35`、`Fork/UI/Commands/ToggleFileStageCommand.cs:56`、`:78`、`:209`、`Fork/Jobs/JobQueue.cs:92`。
- **检出先尝试直接执行。** 干净工作区走快速检出。检出对话框的可选贮藏模式先执行检出，Git 报本地修改将被覆盖时，再保存、重试并恢复。Quick Pull 开启自动贮藏且工作区判为脏时，顺序执行 `stash save`、`pull`、`stash pop --index`，然后按需更新子模块。这条保存路径未开启未跟踪文件纳入选项，和 AweGit 的 `--include-untracked` 属于不同工作量。恢复遇到特定索引冲突会再试一次不带 `--index`。`Fork/UI/Commands/ShowCheckoutBranchWindowCommand.cs:131`、`Fork/UI/Dialogs/CheckoutBranchWindow.xaml.cs:185`、`Fork/UI/Commands/QuickPullCommand.cs:80`、`Fork/Git/Commands/SaveStashGitCommand.cs:26`、`Fork/Git/Commands/ApplyStashGitCommand.cs:8`。

### 文件差异

- **文件清单和文本差异走不同路径。** 提交文件清单通常走 `bt_tree_diff`，出现需要识别重命名的新增和删除组合等情况时回退 Git。选中文件后，再用 Git 生成单文件文本差异，收齐 stdout 后交给 Biturbo 分词并生成托管模型。工作区选择经 10 ms 防抖并丢弃过期结果，已经启动的普通文本 diff 仍会继续。`Fork/Git/Commands/GetRevisionChangedFilesGitCommand.cs:52`、`Fork/Git/Commands/GetRevisionFileChangesGitCommand.cs:76`、`Fork/Git/Diff/Parsing/PatchParser.cs:11`、`Fork/UI/UserControls/CommitUserControl.xaml.cs:1212`。
- **限制默认展示，渲染仍有同步开销。** 大于 5 MiB 的非图片未跟踪文件在 Git 之前拦截。普通预览超过 1,048,576 个 UTF-16 代码单元、摘要预览超过 102,400 个，或差异块存在至少 2,048 个代码单元的长行时，解析后提示手动加载。AvalonEdit 绘制可见行号，编辑器仍同步准备整份展示模型和差异范围的语法高亮。高亮代码中的 100 ms 是日志告警阈值。`Fork/Git/Commands/GetWorkingDirectoryFileChangesGitCommand.cs:114`、`Fork/UI/Controls/FileDiffControl.cs:52`、`Fork/UI/Controls/Editor/Diff/DiffCodeEditor.cs:187`、`Fork/UI/Controls/Editor/Diff/SyntaxHighlighting.cs:122`。
- **摘要展开时读取单文件。** 提交摘要最多列 100 个文件，展开事件在 UI 线程读取并渲染差异。展开大量文件仍可能连续触发 Git 进程和同步渲染。`Fork/UI/UserControls/RevisionSummaryUserControl.xaml.cs:101`、`:141`。

## 已有 Fork 日志耗时

2026-11-26 20:34 至 20:36 的本机 `%LOCALAPPDATA%\Fork\logs\fork.log` 记录版本 2.19.0.0，时点与反编译工程的重建运行截图吻合。日志没有记录执行文件路径或哈希。`UIReady` 是窗口加载后调度的一次 Dispatcher 回调，首屏历史和差异显示需要各自计时。下表均来自这一次会话。`rea-evidence/run-home-2034.png`、`Fork/UI/StartupTimeReporter.cs:31`、`Fork/UI/MainWindow.xaml.cs:210`。

| 阶段 | 耗时 | 日志口径 |
| --- | ---: | --- |
| 进程启动至 `UIReady` | 1,421 ms | 应用启动 57、初始化 690、窗口打开 221、窗口激活 453 ms。第 30 行 |
| 首次仓库资料读取 | 104 ms | 从开始读取到资料更新日志。第 22–26 行 |
| 首次工作区状态 | 65 ms | 从开始读取到准备向 UI 发布，工作区 0 个改动。第 27–29 行 |
| 三次激活后的状态阶段 | 45 / 55 / 50 ms | 从状态读取开始计。第二次另有 42 ms 的仓库资料阶段。第 65–80 行 |
| 批量提交日期读取 | 1 ms | 单次 `bt_get_committer_times`。第 25 行 |

`Benchmarker` 的命令耗时通常受 `LogElapsedTime` 开关控制，默认关闭。现有日志缺少逐批暂存、差异、拉取的完整计时。日志文件在每次启动时覆盖。`Fork/Benchmarker.cs:36`、`Fork/Settings/ForkSettings.cs:2193`、`Fork/ProductionLoggingConfiguration.cs:17`。

遇到索引锁时，普通暂存最多额外等待 2.5 秒再试，提交最多额外等待 4.5 秒再试。两者都是重试间隔之和。暂存、取消暂存和自动 Fetch 的详细反馈受 500 ms 执行门槛影响，手动 Fetch、Pull、Push、Commit 等任务在工具栏下一次采样即可显示。`Fork/Git/Interaction/GitRequest.cs:108`、`:506`、`Fork/Git/Commands/CommitGitCommand.cs:37`、`Fork/Jobs/JobFlags.cs:14`、`Fork/Jobs/JobQueue.cs:36`。

## 同机只读命令耗时

2026-11-27 在 `.lab/real-performance/` 的隔离副本，用 Fork 自带的 Git 2.50.1.windows.1 执行命令。先核对基线输出，每项再预热 2 次、串行轮转采样 20 次，p95 取从小到大第 19 个样本。时间包含启动进程、读取输出和等待退出。命令关闭可选锁和 FSMonitor，两个仓库的 `core.fscache` 为 `true`。首轮前后核对了 HEAD、引用数量和索引哈希。H_FrameWork 在 `44a90021` 有 18,478 条索引记录，状态输出为空。GitButler 在 `dc2bb282fe` 有 31,422 个 HEAD 可达提交、3,183 个引用和 2,407 个标签。

| 命令 | 仓库 | p50 ms | p95 ms |
| --- | --- | ---: | ---: |
| `git --version` | 进程启动参照 | 30.3 | 89.5 |
| `status --porcelain -z --untracked-files=all` | H_FrameWork | 100.4 | 154.8 |
| `status --porcelain -z --untracked-files=no` | H_FrameWork | 94.9 | 150.1 |
| `status --porcelain -z --renames --untracked-files=all -- .gitignore` | H_FrameWork | 43.9 | 94.9 |
| `log --date-order`，HEAD 的首 500 条 | GitButler | 48.4 | 106.0 |
| 同格式，`--skip=5000` 后 500 条 | GitButler | 47.9 | 53.6 |
| 同格式，`--skip=25000` 后 500 条 | GitButler | 53.5 | 58.7 |

首轮标签查询采用 AweGit 当前的日期排序和两个短字段，耗时 267.7 / 342.1 ms（p50 / p95）。两轮补测独立更换 OID 和名称字段。OID 输出改为完整值时，日期排序仍约 268 ms。固定短 OID 后，将名称字段替换为 `%(refname:lstrip=2)`，日期排序的 p50 从 270.9 降至 64.3 ms，这批的 2,407 行输出逐字节一致。Git 的 `:short` 生成无歧义的短名，`:lstrip=2` 只去掉两个路径分量。 [AweGit 标签读取](../crates/git/src/model.rs#L2001) · [Git 字段说明](https://git-scm.com/docs/git-for-each-ref)。

| 标签名称字段（固定短 OID） | 排序 | p50 ms | p95 ms |
| --- | --- | ---: | ---: |
| `%(refname:short)` | `-creatordate` | 270.9 | 321.5 |
| `%(refname:lstrip=2)` | `-creatordate` | 64.3 | 71.6 |
| `%(refname:short)` | 默认引用名排序 | 239.6 | 291.3 |
| `%(refname:lstrip=2)` | 默认引用名排序 | 39.2 | 109.8 |

AweGit 安装包的 Git 2.56.0.windows.1 也用同样的两组字段复测日期排序，`%(refname:short)` 为 262.7 / 316.5 ms，`%(refname:lstrip=2)` 为 65.0 / 66.5 ms（p50 / p95），GitButler 的输出仍逐字节一致。

在独立试验仓库中，分支和标签同名且指向不同对象时，`:short` 返回 `tags/same-name`，`:lstrip=2` 返回 `same-name`，用裸名解析出现歧义提示。嵌套标签 `nest/v1` 在两种格式下都保留。AweGit 侧栏用 `tag.name` 调用检出、定位和删除，性能改造需要确保操作绑定实际标签引用。 [侧栏标签入口](../src/lib/shell/Sidebar.svelte#L509)。

原始样本、参数和输出大小保存在 `.lab/fork-performance/` 下的 `git-cli-baseline.json`、`tag-attributes.json`、`tag-name-format.json`、`awegit-tag-name-format.json`。端到端导航与任务反馈另见 [桌面实测](fork-client-comparison.md#桌面实测)。

## AweGit 耗时问题

| 问题 | 当前证据与应测阶段 |
| --- | --- |
| 标签首次加载、引用失效后重读 | 2026-11-26 的中间构建中，GitButler 标签命令单次 705 ms。打包 Git 复测已定位到生成无歧义标签短名的成本。优化时保留日期排序及标签操作语义，分开计引用读取和侧栏可见时间。 |
| 大工作区扫描、批量写后核验 | H_FrameWork 曾首次读状态 2.38 秒，已预热的后端状态中位数约 117–129 ms。AweGit 已有文件监听、按路径读状态、即时暂存列表和 gitoxide 快路径。一次取消暂存 5,000 文件目录仍记录了 59 ms 主线程长任务。分别测未跟踪很多的工作区、局部合并、回退整仓和列表更新。 |
| 检出、拉取的贮藏和网络长尾 | 旧日志一次拉取 20.086 秒，保存本地改动占 16.370 秒。另一会话的 TLS 失败中，fetch 单步占 60.924 秒。目前常规空拉取已经先 fetch 再判断是否需要保护和整合。复测需统一未跟踪保护范围，单记排队、获取、保存、整合、恢复与写后刷新。 |
| 大差异和快速换选 | AweGit 已限制 Git 输出和预览行数并按可见行高亮。分别量 Git 输出、解析/IPC、首屏高亮绘制与旧请求占位时间。并排场景需对齐自动换行设置，Fork 2.19 并排默认固定关闭换行。 |
| 历史深页和提交图 | AweGit 首次加载 500 条，随后后台每批追加最多 5,000 条，使用虚拟行。续页仍由新 Git 进程按 `--skip` 读取。此次 25,000 偏移的中位数只比首批高 5.1 ms。需要更深历史和多分支拓扑的分项数据，计 Git 遍历、行字段传输及提交图构建后再评估保留游标。 |

既有 AweGit 数字来自 [拉取日志](performance-plan.md#5-2026-11-16-checkout-与-pull-日志复核对照-8f63676c)、[TLS 失败长尾](performance-plan.md#23-正式包约-78-小时会话)、[暂存反馈](performance-plan.md#9-2026-11-17-暂存与取消暂存的先行反馈对照-06121756)和[打开与命令复测](performance-plan.md#13-2026-11-26-真实仓库打开与常用命令复测对照-eaa465ad)。AweGit 实现见 [状态](../crates/git/src/lib.rs#L196)、[暂存](../src/lib/shell/staging.ts#L104)、[差异](../crates/git/src/change.rs#L1471)、[高亮](../src/lib/highlight.ts#L128)和[历史](../src/lib/shell/history.svelte.ts#L172)。Fork 并排换行见 `Fork/UI/Controls/Editor/Diff/SideBySideTextDiffControl.cs:116`。
