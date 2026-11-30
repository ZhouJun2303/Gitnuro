# Fork 2.19 与 AweGit 2.0.20 功能及响应对照 · 2026-11-27

AweGit 应用代码对照 `6971d2a4`，Fork 为 `D:\MyGit\REA_Test\Fork` 的 Windows 2.19.0 反编译工程。文中 `UI/`、`Git/`、`Jobs/` 和 `TabManager.cs` 等 Fork 路径相对于该工程的 `Fork/` 子目录。安装版 `Fork.exe` 的 SHA-256 为 `c9db379471afb69b000381afcbc549b754a1568a497551954ace57dd6592699d`。Biturbo 的行为以托管层传入的参数、返回值及实际调用结果为限。 [样本身份、既有日志与 Git 命令样本](fork-performance.md)。

## 窗口、仓库与工作区

| 用户动作 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| 冷启到主窗口 | WPF 启动先设置 Git 路径、日志、Velopack、IPC 和主题。主窗口同步加载 XAML、工具栏与窗口尺寸。首次使用或需要迁移时有模态窗口。`App.xaml.cs:141,191,227,317`，`UI/MainWindow.xaml.cs:62,210` | Tauri 设置窗口和打包 Git，WebView2 加载页面。主壳读取设置、恢复窗口并注册事件，随后打开会话仓库。 [启动入口](../src/lib/shell/state.svelte.ts#L8539) | 分别量窗口可见、首个控件响应、首条历史和工作区状态。Fork 的 `UIReady` 是 `Loaded` 处理之后派发的回调。 |
| 启动恢复标签、从管理器打开 | 会话同步逐仓检查 `.git` 或 `gitdir`、`commondir`，失败时同步 `rev-parse`，子模块还可能检查父仓。先建标签壳，只给选中的仓库创建侧栏、历史、提交区及详情控件，再启动刷新。`TabManager.cs:85,133,285`，`Git/Commands/ReadGitDirectoryGitCommand.cs:8`，`Git/Commands/OpenGitRepositoryGitCommand.cs:22`，`UI/UserControls/RepositoryUserControl.xaml.cs:735` | 先恢复路径列表并加载目标。分配目标后就可以挂载侧栏、历史区和等待中的工作区。默认分支、全部分支、文件历史与搜索可独立于完整引用清单读取。显式分支或工作树范围可依赖引用。 [主壳](../src/lib/Shell.svelte#L949) · [历史入口](../src/lib/shell/history.svelte.ts#L253) | Fork 失效路径、子模块和长标签列表会拉长 UI 恢复。AweGit 的新路径打开仍有设置、窗口挂载、首读和 WebView2 成本。 |
| 首次显示历史或工作区 | 根据当前视图决定先读仓库资料还是状态。在历史视图，配置、引用、历史、贮藏和子模块等先汇总，批量算领先和落后数，再一次发布仓库资料。相同引用哈希复用提交拓扑。`UI/Commands/RefreshRepositoryCommand.cs:16`，`Git/Commands/RefreshRepositoryDataGitCommand.cs:21` | 状态、引用、领先落后、历史都可单独返回。首次历史通常 500 条，后续最多每批 5,000 条。监听和后台预取在首屏关键路径外启动。 [切换入口](../src/lib/shell/state.svelte.ts#L6167) · [历史分页](../src/lib/shell/history.svelte.ts#L172) | 首屏等待可能落在引用、历史、反序列化或布局任一阶段。只量 `git log` 无法定位这些阶段。 |
| 热切已访问的标签 | 每个活过一次的标签保存 `RepositoryUserControl`、`GitModule` 与原生 `CommitStore`。选中后同一个 `PART_SelectedContentHost` 展示原来控件，选中项、滚动位置和已有数据跟随控件。随后调用刷新，同步编码并原子写入全份设置。`UI/Controls/ClosableTabItem.cs:114`，`TabManager.cs:212`，`Settings/ForkSettings.cs:2703`，`theme/styles/tabcontrol.xaml:152` | 缓存最多 8 个仓库，历史通常合计最多 100,000 行，单个超大视图可保留。切回先恢复选择、历史和滚动，再探测。设置写入在 80 ms 窗口合并后异步执行。 [缓存与切换](../src/lib/shell/state.svelte.ts#L6029) · [设置保存](../src/lib/shell/dialogs.svelte.ts#L1082) | Fork 省去重建控件和第二次冷加载，仍要布局活跃子树并等待设置 I/O。AweGit 省去重读缓存命中的数据，仍有 Svelte DOM 挂载和内容恢复。缓存淘汰后的开销需要单独计时。 |
| 切回期间另有文件变化 | 默认刷新包括跟踪和未跟踪状态。引用哈希没变就保留历史。非激活标签的脏标记通常在上次检查超过 60 秒后排队，3 秒合并后做精简状态读取。任务结果绑定原仓库控件。`Git/SubDomain.cs:18`，`UI/RepositoryStatusManager.cs:23`，`UI/MainWindow.xaml.cs:384` | 针对目标发起 `status_probe`，按监听和指纹决定复用、最多核验 512 个已知路径或全量扫描。仓库切换时淘汰旧仓库可变读取，使用路径和打开代次核对回包。 [探测决策](../src/lib/shell/status-plan.ts#L21) · [读调度](../src/lib/read-scheduler.ts#L146) · [仓库切换](../src/lib/shell/state.svelte.ts#L6097) | 量旧数据出现、新状态可见和点击响应三个时点。目录过多、监听被淘汰或变更路径不完整都会增加核验成本。 |
| 切换工作区 | 先保存旧会话，切换配置对象，清空、检查并重建目标标签，共有仓库也走重建路径。新工作区当前标签才初始化完整控件。`UI/Commands/SwitchWorkspaceCommand.cs:44`，`TabManager.cs:68,85` | 先替换目标标签路径，再加载一个所选仓库。非空工作区之间仍可命中仓库缓存。 [工作区入口](../src/lib/shell/dialogs.svelte.ts#L2031) · [缓存恢复](../src/lib/shell/state.svelte.ts#L6110) | 跨工作区切换与同工作区热切开销不同。标签总数、共同仓库以及路径探测异常都影响结果。 |
| 回到窗口、关闭标签、多个窗口 | 回到窗口可跳过首次激活或特定子窗，普通激活刷新当前仓库并安排后台脏标记。关闭后左邻居优先，保存会话。关闭和清空的调用链移除控件引用，未见在此处逐项取消 Job。`UI/MainWindow.xaml.cs:384`，`UI/Controls/ClosableTabControl.cs:27`，`TabManager.cs:245` | 文件监听触发本地更新。窗口聚焦负责更新检查和按设置自动获取。主窗口与辅助窗口各有 WebView，桌面任务事件可跨窗口发布。监听最多 8 个槽，登记 Git 目录及有限的跟踪目录。 [窗口监听](../src/lib/shell/state.svelte.ts#L8455) · [监听范围](../src-tauri/src/lib.rs#L1229) · [任务发布](../src-tauri/src/tasks.rs#L81) | 分开测回到空闲窗口和后台有变化。Fork 要观察保留多个控件树的内存，AweGit 要观察监听槽被淘汰后的重建扫描。 |

## 进度、取消与任务结束

| 阶段 | Fork | AweGit |
| --- | --- | --- |
| 提交任务 | `JobQueue` 使用默认任务调度器。每仓日志至多 100 项，具体操作决定互斥与可重入性。暂存用 `StageJob`，刷新用作业和子域失效合并。`Jobs/JobQueue.cs:10,92,137`，`UI/Commands/ToggleFileStageCommand.cs:56` | 后端任务按 common Git 目录协调写入，附加工作树共享顺序。不同仓库可并行，后续依赖以 Git 结果为准。前端立即显示队列或待处理标记。 [任务登记和调度](../src-tauri/src/tasks.rs#L470) · [操作模型](operation-responsiveness.md#1-目标和执行模型) |
| 第一次反馈 | 工具栏每 200 ms 在 Dispatcher 读取当前仓库。活跃 Job 可显示忙碌图标。默认 Fetch、Pull、Push、Commit 带 `ShowOnToolbarWhenFinished`，下一次采样可显示详细信息并在完成后留显约 2 秒。暂存、取消暂存和自动 Fetch 使用另一组标记，执行超过 500 ms 后才入选。`Jobs/JobFlags.cs:14`，`Jobs/JobQueue.cs:36`，`UI/UserControls/StatusUserControl.xaml.cs:36,71` | 工具栏跟活动仓库，命令日志内的后台任务跨仓显示，保留最近 15 个完成项。原生事件更新任务，15 秒轮询用于补偿。 [任务队列](../src/lib/shell/TaskQueue.svelte#L7) · [事件监听](../src/lib/shell/task-monitor.ts#L49) · [工具栏](../src/lib/shell/Chrome.svelte#L339) |
| 百分比 | 普通 Git `%` 取当前输出阶段的百分比，阶段变化时数值可回落。视觉填充分配起始 5%。没有计量值时可只有标题和忙碌图标。暂存由 `git add --verbose` 的文件数计算。LFS 每 200 ms 尾读进度文件，按各文件百分比合成后再等工具栏采样。`Jobs/JobMonitorExtensions.cs:37`，`UI/UserControls/StatusUserControl.xaml.cs:102`，`Git/Commands/StageProcessOutputHandler.cs:45`，`Git/Interaction/TailReader.cs:17`，`Git/Interaction/GitLfsProgressHandler.cs:88` | 阶段等权，Git 传输百分比落在执行阶段内，进度单调递增，成功才到 100%。排队、执行、核验分别计时。每个不同进度可能经 `operation-task` 和 `git-progress` 发布，两条事件都有消费者。 [阶段进度](../src-tauri/src/tasks/progress.rs#L14) · [发布](../src-tauri/src/tasks.rs#L81) · [进度状态](../src/lib/tasks.ts#L30) |
| 任务期间切换、浏览 | 工具栏和活动窗口都跟当前仓库。已开启的后台 Job 可继续。选中旧仓后能看回该仓进度。手动 Fetch、Pull、Push 提交参数即关窗。仓库内启动 Clone 时沿用队列并关窗。无仓库时 Clone 及添加子模块仍留模态窗口，前者逐次同步派发进度回调。`UI/UserControls/ActivityManagerUserControl.xaml.cs:313`，`UI/Dialogs/FetchWindow.xaml.cs:61`，`UI/Dialogs/PullWindow.xaml.cs:99`，`UI/Dialogs/PushWindow.xaml.cs:205`，`UI/Dialogs/CloneWindow.xaml.cs:146,274`，`UI/Dialogs/AddSubmoduleWindow.xaml.cs:59` | 可浏览缓存、编辑草稿、切其他仓库。部分同仓读取等待前序写入。文件差异走较窄等待，能跳过仅 Fetch 的任务，历史、引用和状态各有自己的依赖。 [差异命令](../src-tauri/src/lib.rs#L500) · [任务等待](../src-tauri/src/tasks.rs#L470) |
| 完成后更新列表 | 暂存写命令可先显示 100%，继续持有 `StageJob`，局部核验或整仓刷新发布后才开放同一暂存入口。默认作业完成留显时间独立于 Git 用时。`Git/Commands/StageFileGitCommand.cs:41`，`UI/Commands/ToggleFileStageCommand.cs:78,95,116` | 文件级暂存可先移动行并标记等待。后端核验路径、必要时整仓回退后校正。提交的历史、差异等辅助刷新可在任务完成后继续。 [暂存](../src/lib/shell/staging.ts#L104) · [操作模型](operation-responsiveness.md#1-目标和执行模型) |
| 取消 | 工具栏和活动窗口直接从 UI 调用 `JobMonitor.Cancel()`。托管子进程回调发中断并可能同步等待退出 2 秒，Biturbo 进程回调用令牌，内部延时待测。暂存多个路径的 `StageJob` 在多处分支只在未取消时清理，取消后的面板恢复还缺运行复现。`UI/UserControls/StatusUserControl.xaml.cs:182`，`Jobs/JobMonitor.cs:99`，`Git/Interaction/GitRequest.cs:386`，`ProcessExtensions.cs:49`，`UI/Commands/ToggleFileStageCommand.cs:69,148` | 按任务取消或从工具栏按仓库取消，先反馈正在取消，通过异步 IPC 请求终止进程组。部分成功后读回真实仓库状态。 [取消入口](../src/lib/shell/TaskQueue.svelte#L15) · [取消实现](../src-tauri/src/tasks.rs#L600) · [进程组](../crates/git/src/cli.rs#L562) |
| 活动日志与高频输出 | 窗口展开时每 200 ms 同步，选中日志在锁内整份转字符串，变化时整份交给 AvalonEdit。每项字符串长度在该路径没有上限。`UI/UserControls/ActivityManagerUserControl.xaml.cs:211,313,366,399`，`Jobs/JobMonitor.cs:72,159` | 日志面板保留最近 80 条命令，选择后才渲染对应输出。后端仍要读完整输出，并归并回车刷新行。任务进度尝试逐次发布变化，启用长输出时两者都需要测主线程。 [前端日志](../src/lib/shell/state.svelte.ts#L3924) · [输出读取](../crates/git/src/cli.rs#L1080) |

在空闲 Dispatcher 下，从 Job 开始到普通详细反馈的源码门槛约为 0–200 ms，显式 500 ms 延时的入口约为 500–700 ms。上界取决于线程能否及时处理 tick。标题动画约 400 ms，切仓时直接写新标题。采样频率、动画、Git 执行和核验需要分别计量。`UI/UserControls/StatusUserControl.xaml.cs:36,102`，`Jobs/JobQueue.cs:36`。

## 桌面实测

在同一台 Windows 上串行执行。导航共用 `.lab/real-performance/` 的 GitButler 和 H_FrameWork，两个工作区含同一组仓库，选中仓库和标签顺序不同。Fork 从同哈希的安装版程序集副本启动，测量宿主将应用配置、临时文件、日志重定向到 `.lab`，通过 Dispatcher 和 WPF `Rendering` 记录布局和已生成的列表行。AweGit 运行本地 release exe，SHA-256 为 `408a12d2ea99e710792a51780c8a4d58f729b08fbe28edf5a2013c2ab003086a`，使用独立设置和 WebView2 profile，记录 DOM 与 `requestAnimationFrame`。两者使用各自发布所用的 Git 版本，按默认明亮界面测试。表中区间是样本最小值和最大值，单位为毫秒。

| 导航阶段 | Fork，3 轮 | AweGit，2 轮 |
| --- | ---: | ---: |
| 启动后窗口框架或侧栏 | WPF 首次渲染回调 802–955，`UIReady` 929–1,091 | 启动到侧栏已被 CDP 观察到 615–772 |
| 启动后 GitButler 首条历史 | 1,020–1,311 | 1,070–1,458 |
| 启动后 GitButler 首次状态发布 | WPF 状态对象 1,245–1,599 | 另一次原生 Apple 主题样本，在依次打开历史和改动区后观测到状态面板，用时 1,969 |
| 第一次访问已恢复但未加载的 H_FrameWork 标签 | 同步选择处理 31–37，首条历史 72–77，状态发布 418–450 | 活动标签约 8，首条历史 257–666 |
| 两个标签均访问过，来回热切 | 首条历史 16–34 | 首条历史 9–38 |
| 后台新增文件后切回 GitButler | 缓存历史 17–26，状态对象包含新文件 206–364 | 缓存历史 27–39，写文件后切回并打开改动区，观测到指定行 130–153 |
| 切到含共同仓库的工作区 | 同步切换处理 134–219，首条历史 177–278，状态发布 478–712 | 首条历史 12–15 |

Fork 的 `UIReady` 按应用日志使用进程起点，其余启动阶段从探针开始计。首条历史以列表容器在渲染回调中已生成为准，状态以发布到仓库控件的对象为准。该列表的 UI Automation Peer 返回空子节点。宿主中的 Velopack 查找安装目录失败，仓库管理器的空清单回退默认。AweGit 的启动计入 CDP 连接和必要的历史页点击，导航从点击处理到采样看到目标 HEAD 行。样本中的 Fork 状态包含 GitButler 约 623 项、H_FrameWork 约 324 项工作区变化。首次使用、安装器、磁盘冷缓存及多屏输出均在这些测量条件之外。 [AweGit 既有主题和原生窗口复测](performance-plan.md#13-2026-11-26-真实仓库打开与常用命令复测对照-eaa465ad)。`UI/Controls/NoUIAutomationListView.cs:19,99`。

Fork 同工作区内热切通常只等一次到两次刷新帧。工作区切换的同步处理实测达 134–219 ms，来源包含路径检查、控件构造和会话处理。AweGit 此处命中了跨工作区缓存。AweGit 第一次切到未访问标签时，标签约 8 ms 就已选中，首条历史仍有 257–666 ms 的等待。它是打开新内容的等待，界面掉帧还需独立观察。

慢推送 Fork 4 轮，AweGit 2 轮。用隔离仓库的两个提交和本地 bare 远端，`pre-receive` 调用同一 `sleep.exe` 等待 3 秒。Fork 触发 Quick Push，AweGit 从推送弹窗确认时开始计时。两个客户端都在推送结束前切到 H_FrameWork 再切回，并验证远端主分支指向预期提交。

| 慢推送阶段 | Fork | AweGit |
| --- | ---: | ---: |
| 首次出现任务标题及可见进度条 | 80–339 | 约 13，首次非零约 25 |
| 切到 H_FrameWork 的首条历史 | 87–121，该标签首次访问 | 33–53，该标签已预热 |
| 切回推送仓库的缓存历史 | 13–18 | 17–42 |
| 任务完成 | 后两轮观察到 Job 完成 3,421–3,481 | 后端执行 3,565–3,680，面板观察到完成 3,779–3,798 |

原始数据保存在 `.lab/`。Fork 的 `fork-performance/desktop/` 中，导航样本是 `fork-afc3198e`、`fork-17f9a9f5`、`fork-3d11adfb`，推送样本是 `fork-4b7c3471`、`fork-b66bb054`、`fork-4d6bfac1`、`fork-9c61cd7f`，各含 `timeline.txt` 和 `Fork/logs/fork.log`。AweGit 的 `real-performance/` 中，导航样本是 `native-compare-f551a060`、`native-compare-7c8a9e53`，推送样本是 `native-compare-ac202f18`、`native-compare-16945e31`，各含 `samples.json` 和 `logs/awegit-release.log`。脚本为 `desktop/ForkProbe.cs`、`desktop/run-fork.py` 和 `real-performance/native-compare.mjs`。远端样本限本地服务，账户、AI、在线 LFS 等使用源码证据。

## 功能对照

覆盖两边可见的 Git、浏览、设置、集成与维护操作。同一执行路径的单项、批量及参数在同一行。对照入口来自 Fork 的 `UI/Commands/`、`UI/Dialogs/`、仓库侧栏和差异菜单，以及 AweGit 的菜单、命令入口和操作清单。表中等待点来自调用链，运行样本另列。 [AweGit 完整操作清单](operation-responsiveness.md#2-完整操作清单) · [Git 操作枚举](../crates/git/src/ops.rs#L38) · [菜单](../src/lib/shell/menus.ts)。

### 文件、暂存和工作区

| 功能 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| 状态、刷新、脏标记 | `git status --porcelain -z`。仅跟踪项失效时关闭未跟踪枚举并合并旧列表，后台标签有低频脏标记。局部刷新按指定路径合并。`Git/Commands/GetRepositoryStatusGitCommand.cs:12`，`UI/RepositoryStatusManager.cs:23`，`UI/Commands/RefreshFileStatusCommand.cs:13` | gitoxide 状态快路径与 Git 回退。切回先显示缓存，有完整路径批次时先发布局部更新，随后核对整个工作区。 [状态读取](../crates/git/src/lib.rs#L196) · [刷新决策](../src/lib/shell/status-plan.ts) | 首次未跟踪扫描、错误回退、路径列表合并、状态可见。 |
| 文件、目录、多选和全部暂存或取消暂存 | 一次 `git add` 读 NUL 路径，文件回报用于进度。写后再更新列表。新增、删除、未合并或路径长度超过 32,000，以及局部核验失败时回全仓。取消暂存按路径和状态选择一到两条写命令。`Git/Commands/StageFileGitCommand.cs:21`，`Git/Commands/UnstageGitCommand.cs:35`，`UI/Commands/ToggleFileStageCommand.cs:56,78,157,209` | 先移动可预测的文件行并标记等待，Rust 核验后校正，目录大批量时仍有列表计算。 [暂存](../src/lib/shell/staging.ts#L104) · [写入请求](../crates/git/src/ops.rs#L38) | 反馈、写索引、局部或全仓核验、列表可用都需要分项。Fork 索引锁重试的等待间隔合计可达 2.5 秒。 |
| 块和选定行的暂存、取消暂存、丢弃 | 依选中差异生成补丁。丢弃、应用有各自入口。`UI/Commands/ApplyChunkCommand.cs`，`UI/Commands/DiscardChunkCommand.cs` | 固定补丁与文件版本，标记块或行，写后刷新单文件。 [差异操作](../src/lib/shell/diff.svelte.ts) · [Git 写入](../crates/git/src/ops.rs#L38) | 选区生成补丁、校验、写入、重新读取与布局，频繁操作时还要观察迟到结果。 |
| 丢弃、删除、从历史恢复 | 工作区命令按跟踪状态走恢复、清理等路径，历史文件有指定提交还原。`UI/Commands/DiscardChangedFilesCommand.cs`，`UI/Commands/ResetFileToStateAtRevisionCommand.cs` | 排队执行，按实际工作区和索引状态校正。 [文件菜单](../src/lib/shell/menus.ts#L98) · [写入](../crates/git/src/ops.rs#L38) | 批量文件 I/O、回收或重置、二次扫描和部分成功。 |
| 忽略、作者映射 | 生成 `.gitignore` 模板、路径规则。问题链接另在仓库设置。`.mailmap` 专用界面与 `.fakeignore` 入口在本版菜单中未找到。`UI/Commands/ShowAddGitignoreTemplateWindowCommand.cs`，`UI/Commands/ShowAddGitIgnorePatternWindowCommand.cs` | `.gitignore`、用于界面过滤的 `.fakeignore`、独立 `.mailmap` 编辑。 [文件菜单](../src/lib/shell/menus.ts#L98) · [邮件映射](../src/lib/shell/menus.ts#L232) | 模板或规则匹配、工作区状态重读、历史作者列表更新。 |
| 补丁与快照 | 磁盘或剪贴板导入，可应用或创建提交，选定提交范围可 `format-patch --stdout`，另有版本快照导出。`UI/Dialogs/ApplyPatchWindow.xaml.cs:79,90`，`Git/Commands/ExportPatchGitCommand.cs:11`，`UI/Dialogs/SaveSnapshotWindow.xaml.cs` | 从文件或粘贴文本应用补丁，也可创建提交并继续、跳过或中止冲突中的导入。提交范围导出包含起止提交和二进制差异，跳过合并提交。差异菜单可复制补丁和导出指定版本文件。 [补丁](../crates/git/src/patch.rs) · [菜单](../src/lib/shell/menus.ts) | 补丁或归档整体大小、apply 与 am 的行为差异、写后状态核验。 |

### 提交、历史改写、合并、贮藏和冲突

| 功能 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| Commit、Amend、提交并推送 | Commit Job 执行 Git 和 hooks，回 UI 清理说明、按选项推送、请求刷新。索引锁重试的等待间隔合计可达 4.5 秒。`UI/Commands/CommitCommand.cs:132`，`Git/Commands/CommitGitCommand.cs:37` | 固定说明及当前分支，允许新草稿；提交、推送依赖后端真实结果，然后分开刷新。支持模板、签署配置、Sign-off、hooks 选项。 [提交](../src/lib/shell/dialogs.svelte.ts#L850) · [任务](../src-tauri/src/tasks.rs#L470) | hooks、签名、Git 完成、推送排队、首条历史与状态校验。 |
| Reword、Squash、Drop、交互式变基 | 编辑操作序列，Rebase 脚本交给 Fork.RI；单独重写和多选在变基或历史菜单进入。`UI/Dialogs/InteractiveRebaseWindow.xaml.cs`，`Git/Commands/RebaseInteractiveGitCommand.cs` | 编辑排序、reword、squash、fixup、drop，生成功能对应 Git 参数并排队推进。 [改写操作](../crates/git/src/ops.rs#L38) · [弹窗](../src/lib/shell/DialogHost.svelte) | 准备待重排提交、重放、hooks、冲突、真实提交 ID 和图重算。 |
| Merge、Rebase、Cherry-pick、Revert、Reset | 独立参数与确认窗，使用 Git 原生命令和工作区保护；支持快进、不同 reset 模式及冲突继续/中止。`UI/Dialogs/MergeBranchWindow.xaml.cs`、`RebaseBranchWindow.xaml.cs`、`CherryPickWindow.xaml.cs`、`RevertRevisionWindow.xaml.cs`、`ResetBranchWindow.xaml.cs` | 合并、变基和拣选可独立预览，预测在隔离仓库内运行，正式操作分别记录阶段。支持 merge 策略、Revert 不提交和三种 Reset。 [预览](../crates/git/src/flow.rs#L917) · [Git 写入](../crates/git/src/ops.rs#L38) | 用同一合并策略、变更保护和提交范围比较。预览、正式写入和核验独立计时。 |
| Bisect、续跑及中止进行中的操作 | Bisect 开始和标记结果，冲突／重放状态由仓库状态更新，界面显示对应继续或中止入口。`UI/Commands/BisectCommand.cs`，`UI/Commands/ShowAbortConflictWindowCommand.cs` | Bisect、继续、跳过、中止按仓排队，流程窗记录已执行和预测阶段。 [写入](../crates/git/src/ops.rs#L38) · [流程](../src/lib/FlowWindow.svelte#L220) | Git 状态、操作完成和重建文件列表分别检查。 |
| 贮藏全部、选定文件、查看、改名、Apply、Pop、Drop | 支持未跟踪选项、部分贮藏和恢复索引。对特定索引冲突再用不带 `--index` 的恢复路径。`UI/Dialogs/CreatePartialStashWindow.xaml.cs`，`UI/Dialogs/RenameStashWindow.xaml.cs`，`Git/Commands/ApplyStashGitCommand.cs:8` | 支持相应操作和独立 `stash branch` 入口。状态和贮藏分别刷新。 [贮藏分支](../crates/git/src/ops.rs#L922) · [草稿和弹窗](../src/lib/shell/DialogHost.svelte#L1074) | 大量未跟踪文件、保存和应用工作区、本地对象写入、部分冲突。`stash branch` 的独立入口在本版 Fork 菜单范围内未找到。 |
| 合并编辑器、ours/theirs、外部合并 | 内置三栏合并编辑器，可切换方向，支持整侧或块处理和外部工具导出。`UI/Dialogs/SideBySideMergeWindow.xaml.cs:210,349,625,744`，`UI/Commands/RunExternalMergeToolCommand.cs:39` | 按文件读取冲突两侧，保存或恢复冲突草稿，支持内置块编辑、批量选侧以及外部工具。 [冲突草稿](../src/lib/shell/dialogs.svelte.ts#L346) · [工具匹配](../src-tauri/src/tools.rs#L280) | 首个冲突文件、三侧文本读取、编辑布局、写回和状态确认。 |
| 操作历史与结果预测 | 可从活动日志查看当前仓作业和错误，进行中的 Git 流程显示在仓库视图。`UI/UserControls/ActivityManagerUserControl.xaml.cs:313` | 可持久化操作图、已执行及预测步骤和冲突预览。 [流程窗](../src/lib/FlowWindow.svelte#L108) · [流程状态](../src-tauri/src/flows.rs) | 区分后台日志可见、预测返回、真实操作结束和状态可用。 |

### 分支、引用和远程

| 功能 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| 分支创建、删除、重命名、设置上游、固定和隐藏 | 侧栏与参数窗按引用操作，批量计算领先落后，引用哈希相同时复用历史。`UI/Dialogs/CreateBranchWindow.xaml.cs`、`RenameLocalBranchWindow.xaml.cs`、`ChangeRemoteTrackingWindow.xaml.cs`，`Git/Commands/RefreshRepositoryDataGitCommand.cs:162` | 使用待确认引用标记，更新引用、跟踪信息与受影响历史。支持侧栏固定、过滤和批量删除入口。 [侧栏](../src/lib/shell/Sidebar.svelte) · [写入](../crates/git/src/ops.rs#L38) | 引用生效、装饰、领先落后及提交图范围分别发布。 |
| 本地检出、远程检出、Checkout & Sync | 干净时直接检出，指定保护模式先尝试检出，Git 提示改动会被覆盖才贮藏重试。另有 Checkout & Sync 和远程检出作工作树。`UI/Commands/ShowCheckoutBranchWindowCommand.cs:131`，`UI/Dialogs/CheckoutBranchWindow.xaml.cs:185`，`UI/Dialogs/CheckoutAndSyncWindow.xaml.cs` | 预取目标分支，显示切换任务，按本地修改保护范围执行检出、恢复，并分开发布历史和状态。 [检出实现和回归](performance-plan.md#5-2026-11-16-checkout-与-pull-日志复核对照-8f63676c) | 区分干净、保留改动、冲突、未跟踪可能被覆盖和附加工作树。 |
| 标签创建、附注、详情、本地与远程删除 | 标签随批量引用读取，轻量与附注有各自参数。支持单标签或多标签推送。`UI/Dialogs/CreateTagWindow.xaml.cs`、`TagDetailsWindow.xaml.cs`、`PushMultipleTagsWindow.xaml.cs` | 标签侧栏支持相应写入及推送选定标签。日期排序的 `for-each-ref` 使用消歧义短名，GitButler 测得名称字段有约 198 ms 的中位数差值，切换字段时需要保留引用语义。 [标签基准及同名试验](fork-performance.md#同机只读命令耗时) · [查询](../crates/git/src/model.rs#L2001) | 本地写引用、读取全部标签、目标端处理，分别记录。 |
| 远程新增、修改、移除、refspec、删除远程分支 | `EditRemoteWindow` 和额外的自定义 refspec 对话框，远程分支变更随后刷新。`UI/Dialogs/EditRemoteWindow.xaml.cs`、`AddCustomRefspecWindow.xaml.cs`、`RemoveRemoteBranchWindow.xaml.cs` | 远程增删、URL 修改、远程分支删除。侧栏远端右键可编辑 Fetch 和 Push refspec，两组规则经 Git 校验后一次写入共享仓库配置。 [远程表单](../src/lib/shell/DialogHost.svelte) · [refspec 写入](../crates/git/src/remote.rs) | 本地设置写入和服务器拒绝／成功分开。 |
| Fetch、Pull、Push、自动获取和快速命令 | Fetch 后可只失效引用、历史。Push 支持自定义目标、多分支和多标签。脏工作区的自动 Pull 依次保存、整合、恢复，可再更新子模块。`UI/Commands/QuickFetchCommand.cs:41`、`QuickPullCommand.cs:80`、`QuickPushCommand.cs`，`UI/Dialogs/PushWindow.xaml.cs:323`、`PushMultipleBranchesWindow.xaml.cs` | 带 prune、tags 的 Fetch、指定目标和策略的 Pull、普通及 force-with-lease/force Push。可推到自定义分支或完整引用，也可多选本地分支或标签推送，并为选定分支设置上游。空 Pull 先 Fetch 判断，再做必要的保护和整合。 [操作](../crates/git/src/ops.rs#L38) · [空拉取复测](performance-plan.md#6-2026-11-16-空拉取优化对照-edd3e528) | 从排队、传输、保存、合并、恢复和核验分别看。自动贮藏的未跟踪包含范围应先对齐。 |

### 仓库、工作树、子模块、LFS 和分支模型

| 功能 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| 仓库管理器、扫描目录、Init、Clone | 支持仓库管理器、重扫、Quick Launch、显示过滤及模态初始化。Clone 是否驻留模态取决于是否已有仓库。`UI/Commands/RepositoryManager/RescanRepositoriesCommand.cs`、`ShowInitRepositoryWindowCommand.cs`、`ShowQuickLaunchWindowCommand.cs`，`UI/Dialogs/CloneWindow.xaml.cs:146,274` | 最近、固定、工作区、仓库目录扫描，Init 与后台 Clone。远端 clone 后提供打开入口。 [克隆入口](../src/lib/shell/dialogs.svelte.ts#L1334) · [仓库菜单](../src/lib/shell/menus.ts) | 扫描发现、clone 建包和检出、首次开仓各记时。 |
| 附加工作树 | 创建、检出分支为工作树、打开、删除。`UI/Dialogs/CreateWorktreeWindow.xaml.cs`、`CheckoutBranchAsWorktreeWindow.xaml.cs`、`DeleteWorktreeWindow.xaml.cs` | 创建、打开、删除，后端按 common Git 目录协调共享引用和配置。 [操作](../crates/git/src/ops.rs#L38) · [调度](../src-tauri/src/tasks.rs#L470) | 目录创建或删除、当前分支保护、共享引用刷新、另一个工作树可操作性。 |
| 子模块 | 添加、打开、更新、移动、丢弃修改、删除，添加过程保留弹窗。`UI/Dialogs/AddSubmoduleWindow.xaml.cs:59`，`UI/Commands/MoveSubmoduleCommand.cs`、`DiscardSubmoduleChangesCommand.cs`、`UpdateSubmoduleCommand.cs` | 添加、打开、初始化、同步配置、批量或单项更新及删除。排队后可继续其他仓库。 [操作](../crates/git/src/ops.rs#L38) · [弹窗](../src/lib/shell/DialogHost.svelte) | 嵌套下载、checkout 和更新父仓阶段，另测 `sync` 和移动的不同工作量。 |
| Git LFS | 初始化、反初始化、track、fetch、pull、prune、查看状态及锁管理。`UI/Commands/InitGitLfsCommand.cs`、`DeinitializeGitLfsCommand.cs`、`GitLfsPruneCommand.cs`，`UI/Dialogs/GitLfsFetchWindow.xaml.cs`、`GitLfsTrackWindow.xaml.cs` | 清单、Pull、Push、Lock、Unlock 有独立任务。 [LFS 界面](../src/lib/shell/DialogHost.svelte#L1040) · [操作](../crates/git/src/ops.rs#L38) | 测阶段进度和字节实际传输，锁操作的服务端时延单独记录。 |
| Git Flow 和 Lean Branching | Git Flow 创建和完成各分支，有 deinit；另有 Lean Branching 的 start、finish、sync。`UI/Commands/DeinitializeGitFlowCommand.cs`、`LeanBranchingSyncCommand.cs`，`UI/Dialogs/GitFlowInitWindow.xaml.cs`、`LeanBranchingStartWindow.xaml.cs`、`LeanBranchingFinishWindow.xaml.cs` | Git Flow 初始化、开始和完成由一组 Git 操作构成，任务按仓协调。 [Git Flow 实现](../crates/git/src/ops.rs#L2776) | 比较相同分支模型和选项，阶段包括创建、检出、合并或打标、删除。 |

### 历史、搜索、差异和文件浏览

| 功能 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| 提交图、提交加载、排序、过滤、定位 | Biturbo 通过保留游标每批最多 10,000 条拓扑，默认目标 50,000 条，字段 100 行分页并保留 200 项 LRU。滚动靠近末尾补页。支持首父历史及折叠合并。`Git/Commands/GetRevisionStorageGitCommand.cs:10`，`Settings/ForkSettings.cs:1997`，`UI/RevisionsDataSource.cs:265,470`，`Git/RevisionStorage.cs:107` | 首 500 条后继续后台分页。虚拟列表按帧延展图，Git `--skip` 继续读取。局部合并折叠在已加载历史不超过 12,000 条时计算。 [历史](../src/lib/shell/history.svelte.ts#L172) · [折叠](../src/lib/view.ts#L206) | 比较新分支首条、25k/100k 深跳、翻页合并数组、图构建、滚动帧和内存。 |
| 搜索提交、路径、差异、当前图查找 | 提供消息/作者/路径/差异搜索，范围可约束。另有图内 SHA、分支、作者、说明查找，走 Biturbo。`UI/UserControls/SearchTabItem.xaml.cs:247`，`UI/UserControls/RevisionSearchPanelUserControl.xaml`，`Git/Commands/RevisionContextSearchGitCommand.cs:8` | 同类搜索有全仓或分支范围，延迟触发并丢弃过期结果，可用已加载索引定位。 [侧栏](../src/lib/shell/Sidebar.svelte#L587) · [历史调度](../src/lib/shell/history.svelte.ts#L253) | 输入到下个字符、首批结果、快速改变条件后的旧任务占位。 |
| Reflog | `reflog --all --format=%H` 后把 SHA 作为图遍历起点加入显示。`UI/Commands/ToggleShowReflogInRevisionListCommand.cs:26`，`Git/Commands/CreateCommitIteratorGitCommand.cs:37` | 独立分页展示引用日志记录，包含动作与选择器。 [界面](../src/lib/shell/HistoryView.svelte#L26) · [查询](../crates/git/src/model.rs#L2072) | 扩图和读取条目是不同工作量，分别量首屏和深页。 |
| 提交信息、文件清单、比较和摘要 | 清单优先 `bt_tree_diff`，涉及重命名等情况回退 Git。摘要最多列 100 文件，展开调用同步读取和渲染。支持任意提交、工作区比较和独立详情窗。`Git/Commands/GetRevisionChangedFilesGitCommand.cs:52`，`UI/UserControls/RevisionSummaryUserControl.xaml.cs:101,141`，`UI/Commands/CompareRevisionToWorkingDirectoryCommand.cs` | 缓存按提交 ID、比较对象、路径和差异选项取数据。文件列表先于单文件差异。普通提交用第一父边，独立对比仍按选定端点读取。 [历史和详情](../src/lib/shell/history.svelte.ts) · [差异](../crates/git/src/change.rs#L1471) | 输出大小、重命名检测、展开摘要时的 UI 同步用时。 |
| 统一、并排、空白、换行、上下文和大文件 | 单文件 Git stdout 收齐后交 Biturbo 分词。默认限制 UTF-16 代码单元、长行，大未跟踪非图片先按文件大小拦截。AvalonEdit 绘制视口，仍同步构造文本及高亮模型。`Git/Commands/GetWorkingDirectoryFileChangesGitCommand.cs:114`，`UI/Controls/FileDiffControl.cs:52`，`UI/Controls/Editor/Diff/DiffCodeEditor.cs:187` | Git 输出和展示行数有上限，长文件可按需加载，语法处理按可见范围。缓存差异后切换布局，读操作按可见和预取优先级调度。 [差异](../crates/git/src/change.rs#L1471) · [高亮](../src/lib/highlight.ts#L128) | 同一文件、布局和换行，分别量 Git、解析、传输、首屏和滚动。 |
| 提交文件树和原文 | `ls-tree` 每次读一层，展开目录再读子节点，文件内容通过后台任务读取。`UI/UserControls/RevisionFileTreeViewItem.cs:52`、`RevisionFileTreeUserControl.xaml.cs:116`，`Git/Commands/GetRevisionFileTreeGitCommand.cs:10` | 调用 `ls-tree -r --name-only -z`，最多读取 8,000,000 字节再建树。原文内容仍按文件读取。 [树视图](../src/lib/shell/history.svelte.ts#L1003) · [查询](../crates/git/src/model.rs#L2099) | 宽树先开根目录、点开深路径、树构建 IPC 和首次行布局。 |
| 文件历史、目录历史、行历史 | 文件用 `log --follow --name-status` 跟踪重命名，另有目录分组历史和基于 `git log -L` 的差异块或选定行历史。`Git/Commands/GetFileHistoryGitCommand.cs:9,37`，`UI/Controls/Commands/HunkHistoryCommand.cs:28`，`UI/Dialogs/FileHistoryWindow.xaml.cs:181,203` | 文件与路径历史按页读取。所选差异行可通过 Git log -S 按文本调用 `pick_history`，适合找字符串增删。 [文件查询](../crates/git/src/model.rs#L430) · [行历史入口](../src/lib/shell/diff.svelte.ts#L1584) · [后端](../src-tauri/src/lib.rs#L2660) | 对比时按重命名、目录范围、行号追踪及按文本查找各自查询语义选样本。 |
| Blame、历史多版本、向前向后 | 可沿版本时间线返回前后结果，读取所选版本差异和父提交的 blame。`UI/Dialogs/BlameWindow.xaml.cs:185,242,269,562` | 先展示正文，按可见范围请求 200 行归属，已有数据可直接显示。 [客户端](../src/lib/shell/diff.svelte.ts#L530) · [桌面命令](../src-tauri/src/lib.rs#L656) | 分别量原文、可见归属和完整归属，跨版本导航是单独动作。 |
| 图片、二进制、PDF 与外部预览 | 像素差、擦除和叠加，TGA 使用原生解码路径。`UI/UserControls/BinaryDiff/BinaryDiffUserControl.xaml.cs:409`，`PathHelper.cs:63` | 图像对比、PDF 内嵌以及按扩展名生成历史版本副本，可追踪和清理该副本。 [提交详情](../src/lib/shell/CommitDetail.svelte#L177) · [文件历史](../src/lib/shell/FileHistoryPane.svelte#L82) | 文件解码、位图内存、像素计算、外部进程启动。 |
| 仓库概览、统计、已合并分支 | 仓库概览有作者和提交，另有仓库统计窗及 Benchmark。`UI/Dialogs/RepositoryOverviewWindow.xaml.cs`、`RepositoryStatisticsWindow.xaml.cs`、`BenchmarkWindow.xaml` | 汇总、磁盘、文件计数及过期分支读取按需触发。 [仓库菜单](../src/lib/shell/menus.ts#L232) · [命令](../src-tauri/src/lib.rs) | 首开与后台完整统计分开看，量大目录的 I/O 竞争。 |

### 界面、设置、托管与维护

| 功能 | Fork | AweGit | 等待点 |
| --- | --- | --- | --- |
| 滚动、多选、折叠、列表、树形、布局 | WPF 虚拟历史列表，提交列表可换方向，侧栏和文件分组复用控件。`UI/Controls/NoUIAutomationListView.cs`，`UI/Commands/SwitchRevisionListOrientationCommand.cs` | 虚拟列表、框选和由文件数据切换的列表、树形及组合布局，滚动按帧合并。 [视图](../src/lib/view.ts) · [主壳](../src/lib/Shell.svelte) | 测大量选择、滚动和布局切换，避免用 `IsVisible` 代替实际帧间隔。 |
| 主题、字号、语言、快捷键、自定义布局、仓库配置 | 使用 WPF 主题资源、Layout Scale、偏好与仓库设置，支持跟随系统主题和命令面板。`App.xaml.cs:246`，`UI/Dialogs/PreferencesWindow.xaml.cs`、`RepositorySettingsWindow.xaml.cs`，`UI/Commands/IncreaseLayoutScaleCommand.cs` | 支持主题、字号、语言和快捷键，显示先更新、设置合并保存，仓库配置由后端核验。可导入 Fork 设置。 [偏好](../src/lib/shell/PrefsDialog.svelte) · [设置保存](../src/lib/shell/dialogs.svelte.ts#L1082) · [导入](../src-tauri/src/settings.rs) | 切主题的资源重建、字体加载、同步读写与持久化。 |
| 空白窗、历史窗、Blame、合并、流程、窗口位置 | WPF 辅助窗按功能使用独立或模态显示，主窗启动应用几何和主题。`UI/MainWindow.xaml.cs:62`，`UI/Commands/ShowRevisionInSeparateWindowCommand.cs`，`UI/Dialogs/ForkDialogWindow.cs` | 主窗、辅助 WebView 管理位置与生命周期，历史、Blame、原文、合并和流程等按功能加载。 [主壳](../src/lib/Shell.svelte) · [流程窗口](../src-tauri/src/flow_window.rs) | 区分首次创建窗口、同窗口内换内容和复用已开窗口。 |
| 账户、浏览器登录、SSH、凭证 | 托管服务窗口处理 OAuth 登录及凭证辅助，独立 SSH 密钥选择和生成窗。`UI/Dialogs/Accounts/OAuthWebFlowHelper.cs`、`AccountsWindow.xaml.cs`、`ConfigureSshKeysWindow.xaml.cs`、`GenerateNewSshKeyWindow.xaml.cs` | 登录、设备码、取消、连接测试、账户发现和导入、远程绑定、SSH 配置和密钥生成独立于仓库写队列。 [账户页](../src/lib/shell/AccountsPage.svelte) · [账户实现](../src-tauri/src/accounts.rs) | 本地表单、外部浏览器、等待认证回调、校验和保存。 |
| PR、Issues、问题链接、通知、创建远程仓库 | 按远程分页 PR，GitHub/GitLab/Gitea 和 Bitbucket 系列有对应服务。Issues 如 GitHub/GitLab/Gitea，实际显示受服务能力开关影响。可按仓或共享正则转问题链接。`UI/UserControls/PullRequestsTabItem.xaml.cs:250,266`、`IssuesTabItem.xaml.cs:244,260`、`UI/UserControls/RepositorySettings/IssueTrackerUserControl.xaml.cs:49,157` | 支持 GitHub/GitLab PR 和 GitHub 通知，支持标记已读、链接和托管仓库创建入口。账户支持范围更广，PR/通知取决于具体服务。 [托管](../src-tauri/src/forge.rs#L25) · [提交链接](../src/lib/shell/history.svelte.ts#L959) | 按账户服务、页数和相同网络条件比较。Issues 与通知对应不同接口。 |
| AI 提交说明、审查、模型和连接 | 审查按分支或 SHA 段，包含 Claude 适配，提交说明入口随当前暂存内容。`UI/Dialogs/AiCodeReviewWindow.xaml.cs:46,66,208,266`，`Git/Commands/AiAgent.cs:9` | 可配 OpenAI 兼容端点、模型和连接测试，生成／审查为独立任务，结果按提交范围或暂存版本绑定。 [AI 后端](../src-tauri/src/ai.rs#L250) · [命令](../src-tauri/src/lib.rs#L3068) | 差异集合、请求、返回文本、格式化和草稿合并分别计时。 |
| 终端、默认应用、资源管理器、差异及合并工具 | 模板填入版本临时路径和参数，再启动外部工具。支持外部编辑器和仓库终端。`UI/Commands/RunExternalDiffToolCommand.cs:159,193`、`RunExternalMergeToolCommand.cs:39,48`、`OpenRepositoryInShellToolCommand.cs` | 按扩展名及优先级匹配外部工具，从 Fork 导入配置。历史副本可启动和清理，Windows 另有拉取前后协调已开 Excel 文件。 [工具](../src-tauri/src/tools.rs#L280) · [Excel](../src-tauri/src/excel.rs#L22) | 临时文件准备、第三方应用启动和退出后的核验。 |
| 自定义命令、剪贴板、文件选择和导出 | 仓库共享命令可有结构化表单、程序、URL 或 shell 目标。复制和导出由各菜单触发。`Git/Commands/GetCustomCommandsGitCommand.cs:10`，`UI/Commands/RunCustomCommandCommand.cs:17,41`，`UI/CustomCommands/CustomCommandManager.cs` | 全局或按仓命令，可提示输入。复制路径、提交 ID、补丁等，文件选择完成后启动后续任务。 [偏好](../src/lib/shell/PrefsDialog.svelte#L882) · [命令菜单](../src/lib/shell/menus.ts#L335) | 单独观测系统弹窗占用、命令输出、文件写入和触发的状态刷新。 |
| 字体、更新、Git 运行时和诊断 | 更新窗口在下载中保留模态，Velopack 提供百分比，Git 更新还有解压与清理独立阶段。活动管理器和内置 Benchmark 可看阶段。`UI/Dialogs/UpdateWindow.xaml.cs:63,79,123`、`UpdateGitWindow.xaml.cs:41,67`，`UI/Commands/ShowBenchmarkWindowCommand.cs:9` | 字体发现、内置或 Google 字体下载、可取消更新、发布说明、命令耗时和诊断面板。 [字体](../src-tauri/src/fonts.rs) · [更新](../src-tauri/src/updates.rs) · [历史实测](performance-plan.md) | 区分服务端检查、下载、解压、磁盘替换和窗口是否仍能互动。 |

## 耗时问题清单

| 场景 | 已定位的开销 | 仍需核对的量 |
| --- | --- | --- |
| AweGit 第一次开仓、首次切冷标签 | 同一工作区首次访问 H_FrameWork，活动标签约 8 ms 即可见，首条历史为 257–666 ms。Fork 的对应状态和首条历史也相隔数百毫秒。 | 按 Git 进程启动、提交读取、提交图和首行挂载拆开。启动另量 WebView2 和应用初始化。 |
| AweGit 引用首次枚举及失效 | GitButler 标签查询的消歧义短名字段在捆绑 Git 下中位数 262.7 ms，去掉固定前缀的同批查询 65.0 ms。同名分支及标签的语义需要保留。Fork 还存在约 20% 概率的旧 CLI 引用校验路径。 | 含同名、嵌套和附注标签的侧栏发布与操作正确性，以及 Fork 的引用长尾。 [命令基准](fork-performance.md#同机只读命令耗时) |
| 两边后台有变更时切回 | Fork 热历史 17–26 ms，新增项状态 206–364 ms。AweGit 本样本从写入到改动行 130–153 ms。大批次写入时，是否全扫取决于文件状态、监听和局部路径资格。 | 跟踪变更、未跟踪大量新增、监听溢出、暂存目录，与状态发布和列表布局分项对照。 |
| Fork 工作区切换同步段 | 两标签样本的处理函数 134–219 ms。恢复标签时遇到错误路径、附加工作树或子模块可增大同步开销。 | 分别记录路径探测、同步设置保存、控件构造和第一帧。另测多标签所保留的内存。 |
| 进度显示、取消和长输出 | 本地慢推送首次显示为 Fork 80–339 ms、AweGit 约 13 ms。Fork 活动日志复制整份输出，托管 Git 的取消回调最多同步等 2 秒。AweGit 的变化事件可能逐次发布，任务表重算取决于更新频率。 | 大量输出时面板开关、暂存 100% 到列表可用、Cancel 到下一次点击、任务日志切仓及内存。 |
| 文件树、历史深页、大差异及 Blame | Fork 延迟枚举子树、分开提交边和字段，仍有同步摘要差异展开及长行模型构建。AweGit 递归建树、IPC、可见区高亮、图分帧与 Blame 归属分别消耗时间。 | 用同一版本、过滤、差异选项和换行设置，采集首屏、25k/100k 跳转、连续换选和峰值内存。 |
| Fetch、Pull、Push 及贮藏长尾 | 既有 AweGit 20.086 秒 Pull 中，保存改动占 16.370 秒。另一会话 TLS 失败的 fetch 步骤占 60.924 秒。本轮 3 秒慢推送验证任务期间能切仓。 | 对齐未跟踪保护、分支策略、远端返回与 LFS，分别量网络、工作树写入、冲突核验以及 UI 反馈。 [既有性能记录](performance-plan.md) |

Fork 内置 `Benchmark...` 分别测 Git 进程基线、状态、旧版引用、CLI 提交和 Biturbo 首批历史。每组 7 次，取去掉两端的 5 次均值。Biturbo 组复用 `CommitStore`，配置及引用读取在计时范围之外。其总分累加前四组后除以五，比较时保留各组原值和范围。`UI/Commands/ShowBenchmarkWindowCommand.cs:9`，`Git/Commands/BenchmarkGitCommand.cs:72,103,144,160`。

## 2026-11-27 AweGit 移植复测，对照 `6971d2a4`

Fork 先显示仓库控件，并复用已访问标签的历史与滚动位置。AweGit 沿用已有仓库缓存，首次访问时先发布可选择的提交行，远端可达性检查稍后补上本地、远端和已推送标记。标准上游直接读配置和引用，自定义映射交给 Git。标签按创建日期排序，显示名固定剥去 `refs/tags/`，定位、检出和删除使用各自需要的引用形式。 [首次历史](../src/lib/shell/history.svelte.ts) · [引用读取](../crates/git/src/model.rs)。

普通快进拉取会检查已获取的跟踪分支。远端新树与本地修改路径无交集时，由 Git 直接快进并保留暂存与未暂存内容。路径有交集时沿用自动贮藏和恢复，特殊配置沿用 Git 原生拉取。同步命令共用一次设置读取，没有已配置的账户令牌时跳过凭据目标枚举，普通 Git 凭据流程仍按 Git 配置运行。 [快进条件](../crates/git/src/pull.rs) · [本地改动保护](../crates/git/src/autostash.rs) · [同步入口](../src-tauri/src/lib.rs)。

Git 输出在启动子进程前绑定任务，约每 50 ms 合并传输更新，传输结束的样本即时交付。远端校验或钩子等待期间，工具栏仍显示最近一次真实进度。队列、阶段和核验状态直接发布，完成后的任务快照才到 100%。工具栏跟当前仓库，后台任务继续在活动面板显示。进度填充改用主题纯色，降低 Windows WebView2 首次绘制开销。 [Git 输出](../crates/git/src/cli.rs) · [任务发布](../src-tauri/src/tasks.rs) · [工具栏样式](../src/lib/shell/Chrome.css)。

### 同机桌面前后对照

Windows 上对照 `6971d2a4`、含桌面 IPC 权限修复的首轮构建、以及含进度绘制和传输更新修正的最终构建。三版使用相同设置、打包 Git 和输入仓库，表内每项各两轮。每次启动用独立的 WebView2 配置。启动到首条历史包含 CDP 接入和按需打开历史页。切换从点击到目标 HEAD 行可见。推拉从弹窗确认到活动面板观察到 `completed`，远端为隔离的本地 bare 仓库。

| 场景 | 旧版 | 首轮构建 | 最终构建 |
| --- | ---: | ---: | ---: |
| 进程启动到侧栏可见 | 576–585 ms | 646–680 ms | 628–717 ms |
| 进程启动到 GitButler 首条历史 | 1,084–1,195 ms | 1,151–1,264 ms | 1,096–1,339 ms |
| 首次切到 H_FrameWork 的首条历史 | 208–362 ms | 69–75 ms | 188–219 ms |
| 已访问过的两个标签来回切换 | 9–47 ms | 10–34 ms | 8–39 ms |
| 切到含共同仓库的工作区 | 12–14 ms | 12–14 ms | 12–14 ms |
| 后台新增文件后切回，改动列表出现指定文件 | 138–139 ms | 128–136 ms | 131–138 ms |
| 拉取，已获取上游，192 个无交集改动文件，远端等 2 秒 | 4,230–4,232 ms | 2,634–2,691 ms | 2,505–2,527 ms |
| 推送，远端等 3 秒 | 3,701–3,785 ms | 3,705 ms | 3,529–3,544 ms |
| 推送，远端无固定等待 | 504–612 ms | 476–900 ms | 927–945 ms |
| 慢推拉确认到进度条可见 | 12–15 ms | 12–13 ms | 11–13 ms |
| 慢推拉期间切换已缓存的仓库 | 8–23 ms | 7–16 ms | 7–15 ms |

最终两轮拉取均核对 HEAD、工作区、索引和本地文件修改时间。省掉的处理包括贮藏保存和恢复。首轮构建的 fetch 在一个样本用时 2,291 ms，其中 2 秒为设置的等待，随后快进合并 58 ms。冷启动到侧栏和首条历史仍有波动。最终首次切到 H_FrameWork 的一轮在 8 ms 激活标签，历史 IPC 为 69 ms，目标行在 188 ms 可见。

每轮推送均核对远端引用。同一耗时探针下，慢推送的后端执行加核验从 3,549–3,593 ms 到 3,484–3,505 ms，额外开启帧跟踪的两轮为 3,573–3,656 ms，活动面板观察到完成为 4,050–4,098 ms。无固定等待时，旧版后端为 423–502 ms，最终同口径两轮为 497–560 ms，活动面板观察有额外等待。完成前关闭活动面板的最终明亮主题两轮，工具栏从确认到进度消失为 413–579 ms。推送的改动主要改善进度及时性和操作期间的响应，短推送端到端仍有长尾。真实网络、带身份验证的远端和在线 LFS 的耗时还需实机数据。

样本位于 `.lab/real-performance/` 下的 `native-compare-<后缀>`，各目录含 `samples.json` 和 `logs/awegit-release.log`。旧版 SHA-256 为 `408a12d2ea99e710792a51780c8a4d58f729b08fbe28edf5a2013c2ab003086a`，首轮构建为 `cf0ec6b7d91e16c5feecce0eb2fca834182af81b800b9935e5eef9254acc615c`，最终构建为 `a2c49948799bf9f74b2f046357d53137a8dd2ebb1a55b5a82574eebe902e5bbf`。

| 场景 | 旧版目录后缀 | 首轮构建目录后缀 | 最终构建目录后缀 |
| --- | --- | --- | --- |
| 启动与切换 | `11164d73`、`d6086427` | `c0edc3a4`、`d8c94ced` | `926dccac`、`089c0fe9` |
| 拉取 | `f108888e`、`06c5582a` | `751eb53a`、`56e0e821` | `1657f4eb`、`cfc87a99` |
| 慢推送 | `d39f33a3`、`bc33b359` | `6b56c327`、`fbca3829` | `206186af`、`4bbc19b3` |
| 无固定等待的推送 | `cf8cf0fe`、`3691a575` | `b0ab66ea`、`a20d33fd` | `c972e7f8`、`e61478f0` |

### 进度绘制的帧跟踪

首次推送时，活动面板保持关闭，仍记录到约 190 ms 的帧间隔。`native-compare-43a4cbfc/trace.json` 中，渲染主线程在这段时间继续处理输入和 IPC，WebView2 的 `CrGpuMain` 执行约 198 ms 的任务，同期有约 190 ms 的 `DawnPlatformImpl::RunWorkerTask`。复用同一个 WebView2 配置后仍可复现。仅在诊断时切换图形后端，最长帧间隔降到 40–43 ms。

同一构建逐项覆盖样式时，仅移除进度填充阴影的三轮最长帧间隔为 172–199 ms，仅把填充渐变改成纯色的三轮为 50–89 ms。样本分别为 `8740c5b1`、`4d4944c5`、`b6980cd7` 和 `a7d3629d`、`81eb1131`、`43219ea7`。源码改动落在填充颜色，仍使用正常的 Windows WebView2 启动配置。

活动面板保持关闭，经典白色下从确认推送采样到进度条消失。两份只相差填充样式的 release 构建各跑两轮，渐变版单轮最长帧间隔为 193–223 ms，纯色版为 27–99 ms。最终构建在经典白色为 42–88 ms，Apple 为 19 ms，VS Code 黑色为 94 ms。样本依次为 `ba976276`、`21444e12`，`aa3f4870`、`1dedf59a`，及 `e8164e66`、`fcc82eff`、`51f6ecae`、`78bc9df8`。

最终慢推送的独立帧探针 `b662a91f` 和 `5d0c3f8b` 在确认后 321–328 ms 观察到 66% 的传输阶段进度，远端钩子仍在等待。推拉进度在可见采样中单调增加，切到其他仓库时未显示原任务，核验成功快照为 100%。慢推拉过程中含活动面板交互的样本仍观测到 89–111 ms 的帧间隔。

`pnpm check` 通过。历史、拉取、Killer 推送和进度单元测试共 44 项通过，桌面后端 192 项通过，6 项按测试配置忽略。三套主题的 81 项定向界面回归通过，进度和操作响应的 54 项在样式改动后复验通过。

## 2026-11-27 状态刷新与自定义推送复测，对照 `b5510493`

Fork 把指定路径的状态合并进已有文件列表，完整状态由后台任务另行刷新。AweGit 切回已访问的仓库时立即显示缓存，等 HEAD 和索引相同、监听器提供完整的小批路径时先发布这些路径，随后扫描全仓。监听范围遗漏的变更、批量新增和忽略规则修改由完整扫描校正。普通推送由 Git 联系远端并确认结果。推送弹窗可指定分支名或 `refs/for/review` 等完整引用。 [状态刷新](../src/lib/shell/status-plan.ts) · [Git 推送](../crates/git/src/ops.rs)。

两份 Windows release 构建在经典白色主题下串行执行。试验仓库含 25,000 个跟踪文件。每个版本每类场景各两次，选中其他标签后才改动工作树。可见时间从点击切回开始，后端时间取命令日志。指定路径场景等监听器报告单个新文件后切回。批量场景在子目录中加入 700 个文件后立即切回。

| 观测项 | `b5510493` | 本轮构建 |
| --- | ---: | ---: |
| 批量场景中缓存行可见 | 43–45 ms | 33–37 ms |
| 指定路径场景中新增行可见 | 334–858 ms | 101–113 ms |
| 指定路径的后端读取 | 18–20 ms | 24–26 ms |
| 指定路径发布后的全仓核对 | 样本中未执行 | 219–294 ms |
| 700 个新文件中的首条可见 | 351–357 ms | 352–355 ms |
| 进程树工作集采样峰值 | 454–475 MiB | 472–493 MiB |

指定路径更早显示，后端单次读取用时略有增加。700 个新增文件的首条可见时间接近，两版在这组真实监听样本中均显示了新增行。三套主题另用受控的静默监听器验证新路径仍能被全仓扫描发现。工作集包含 WebView2 和 Git 子进程，区间来自短时间轮询采样。原始记录位于 `.lab/status-switch-fork/desktop-serial.log`，目录中的 `samples.json` 保留分段数据。计时的本轮构建使用相同的状态刷新实现，构建于推送 IPC 字段更名前。

MSI 提取版移除嵌套 `.gitignore` 和 `.git/info/exclude` 内的规则后，变更列表自动显示原先被忽略的两个文件。样本位于 `.lab/status-switch-fork/candidate-ignore-4d8853a8`。

Windows 生成了 x64 MSI 和 NSIS 安装包。两版均用 MSI 管理提取出的程序、独立配置和两块 100% 缩放的显示器测试。主窗口与流程窗口移到左侧副屏，重启后原位置和尺寸均恢复。包内 MinGit 完成公开 GitHub 仓库的匿名浅获取，用时 4,144 ms，随后通过桌面 IPC 对同一仓库的 Fetch 三次用时 1,282、1,377、1,952 ms。桌面推送使用隔离的本地远端，普通推送恢复了远端已删除而跟踪引用仍保留的 `main`，自定义推送写入了 `refs/for/review`，随后核对两个远端引用和本地上游配置。样本位于 `.lab/status-switch-fork/` 的 `baseline-windows-2862a7bf`、`candidate-windows-1f55157a`、`candidate-network-0c6427c3` 和 `candidate-push-b90004dc`。混合 DPI、带身份验证的远端与在线 LFS 留待相应环境验证。

`pnpm check` 通过。`pnpm test` 共 481 项通过，6 项按配置跳过。首次定向回归有一次 Fetch 后未观察到提交读取，随后该用例在三套主题累计复跑 15 次通过。补充上游提交 ID 和独立分支提交的校验后，95 项定向界面回归全部通过。
