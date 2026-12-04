# AweGit

AweGit 是 Windows 和 macOS 上的 Git 客户端。界面用 Tauri 2 和 SvelteKit，后端是 Rust。状态用 gitoxide 读取，差异文本、历史和写操作走本机的 `git`。

**[中文](#中文) · [English](#english)**

| 历史视图 | 操作与冲突流程 |
| --- | --- |
| ![历史视图](docs/screenshots/history.png) | ![操作与冲突流程](docs/screenshots/flow.png) |

---

## 中文

### 功能

- **工作区与标签页**：给源码目录起别名（工作 / 个人），克隆和打开都从那一层开始。每个工作区记住自己的仓库、打开的标签和当前标签；标签可以改名、上色、竖排，关闭后能重新打开，标题栏可以显示工作区名。
- **本地试验隔离**：仓库根目录的 `.fakeignore` 用 `.gitignore` 语法，把本地测试文件从变更列表里藏起来，不改 Git 自己的忽略规则。全部暂存和提交前会把匹配的已暂存文件移出，不会误提交；冲突文件始终显示。
- **变更与提交**：分栏差异、语法高亮、行内改动标记、空白显示或忽略、上下文行数、自动换行；按块暂存、丢弃或复制。提交主题强制写成 `type: 描述`，支持 AI 生成简单或详细说明、提交并推送、修订、署名、签名和跳过钩子。已暂存一栏显示本次提交的总大小；偏好设置里可以给提交总大小和单个文件设上限，超过时出现感叹号，点击查看明细。
- **历史与差异**：提交图支持当前分支、所有分支或自定义多分支筛选，可逐个勾选并一键清除；领先 / 落后、远程缺失和未推送都有标记；按说明或内容搜索提交；文件历史、追溯、引用日志、任意版本的文件内容；提交统计和 mailmap；文件历史和提交详情直接展示图片的前后版本，工作区图片差异支持并排、滑动、洋葱皮和像素差分。`.xlsx`、`.xls`、`.xlsb`、`.ods` 表格按单元格比较，并排标出新增、删除和修改的单元格，可切换工作表、跳到上一处或下一处变更，也可以只看当前版本。侧栏标签按时间倒序，目录分组按组内最新标签排列。
- **补丁与引用**。历史右键可将单提交或包含首尾的提交范围导出为一个 `.patch` 文件，保留二进制差异并跳过合并提交。仓库菜单可从文件或粘贴文本导入补丁，应用到工作区和索引，或保留原作者与说明创建提交。侧栏远端右键可编辑 Fetch 和 Push refspec。推送按钮右键可多选分支或标签，并为选中的分支设置上游。
- **合并与冲突**：左右两侧是对方和自己的版本，只勾一侧就保留那一侧，两侧都勾按顺序合并；多个冲突文件可以批量保留同一侧。全文冲突预览默认关闭，可在偏好设置的差异页打开，避免大文件展开全文卡住界面。内置合并直接打开可拖动、缩放的独立窗口，重启后记住位置、大小和最大化状态；关闭或切换文件前保护未应用的选择和草稿，保存失败可继续修改并重试。也可交给外部合并工具；工作区不干净时先自动贮藏；有未选择的冲突时不能完成解决。冲突时变更栏有带动画的 AI 解决按钮，确认后按冲突类型生成任务，交给已经安装的 Agent CLI 或桌面程序，由它修改并暂存，不代为提交。右键本地分支、远程分支或工作树，选择 AI 合并。确认框会显示提示词以及源分支和目标分支，这些都可以修改，然后启动已检测到的 Agent 桌面或终端 CLI 来解决合并。长提示词会保存为 UTF-8 Markdown，CLI 和桌面程序会收到文件路径。桌面程序也可从剪贴板粘贴短提示词或长提示词的文件路径。
- **操作与冲突流程**：操作因待解决冲突停下时，自动打开只读的流程窗口，沿时间轴展示保存本地修改、获取、整合、恢复和结束各阶段的提交、文件、命令与时间。日志保存在仓库的 Git 目录里，支持中断恢复、重复冲突关联和后续步骤预测；自动打开和解决后自动关闭都能在偏好设置里关掉。
- **远程与托管**：获取、拉取、推送会记住修剪、标签、变基这些选项；推送默认带 `--force-with-lease`；可以提交后立即推送，建标签时一起推。开启 Killer 推送后，推送被远程新提交拒绝时会自动拉取并重推一次，冲突则中止并恢复现场；开启时推送图标变为实心。首选项的账户页按远程主机选用已登录账号，覆盖常见托管和自建主机。添加或修改远程地址时，弹窗按地址显示将使用的已同步账号。可以用系统浏览器登录，也可以粘贴令牌并测试连通。阿里云代码托管走 codeup.aliyun.com，登录打开 account.aliyun.com。SSH 远程仍走密钥。通知和拉取请求在窗口内。HTTP / SOCKS 代理、证书和 SSL 校验在网络页。
- **仓库工具**：文件菜单可以克隆、打开或新建仓库，克隆在后台进行。还包括 Git Flow、交互变基、拣选、还原、压缩、软 / 混合 / 硬重置、二分查找；贮藏可以只收选中文件或从贮藏建分支；子模块、LFS 锁定、批量删除已合并分支；自定义命令可以给所有仓库或只给当前仓库，需要时再提问；SSH 配置、终端和文件管理器都能从仓库菜单打开。项目标签的 AgentGUI 打开已检测到的 Agent 桌面，并带上当前仓库。
- 在侧栏的**工作树**中新增或管理检出目录。可检出已有分支、从引用新建分支，或以游离 HEAD 检出提交。右键可查看工作树历史、比较独有提交和文件差异，或在标签页、终端、文件管理器、编辑器中打开。删除前可查看本地改动、将游离提交保存为分支。管理界面也支持锁定、移动、修复链接和预览失效记录后清理。
- **窗口与体验**：历史、文件内容和合并可以单独开窗口；快速启动搜索命令和文件；命令记录分开用户操作、后台、错误和通知；文件被占用时点名程序与 PID 并给出解除步骤；更新可以下载安装包并静默安装；Fork 设置可以导入。语言支持中文、英文或跟随系统；主题提供 Apple Liquid Glass（默认）、经典白色、VS Code 黑色，也支持跟随系统，独立窗口同步切换。
- **字体**：偏好设置 → 字体分别配置界面与代码字体、字号和字重，提供中英文与代码即时预览及恢复默认。可以浏览 Google Fonts 官网，粘贴字体名称或页面链接，显示「已识别，可下载」后下载并添加；也有常用字体快捷选项。下载提供进度条、百分比和已下载大小，页面显示保存路径和打开目录按钮；字体按需下载、离线缓存，不增加安装包中的字体资源。

### 下载与安装

安装包发布在 [GitHub Releases](https://github.com/ZhouJun2303/Gitnuro/releases)。版本清单是 `release` 分支根目录的 `latest.json`。

- **Windows**：NSIS 的 `AweGit_<版本>_x64-setup.exe` 和 MSI。安装包自带 MinGit 2.56.0，日常操作不需要另装 Git。当前版本是 2.1.3，安装包文件名是 `AweGit_2.1.3_x64-setup.exe` 和 `AweGit_2.1.3_x64_en-US.msi`。
- **macOS**：磁盘镜像在 `target/release/bundle` 或 Releases。使用系统 Git，不打包 MinGit；没有 Developer ID 签名时安装包未签名、未公证，需要在系统设置中允许打开。

设置保存在 Windows 的 `%APPDATA%\AweGit\settings.json`、macOS 的 `~/Library/Application Support/AweGit/settings.json`。API key、代理密码和各平台 token 放在系统凭据库，配置文件里这些字段是空的。

### 快速开始

需要 Node.js、pnpm 和 Rust 工具链。Windows 的 PATH、WinLibs 和工具链细节见 [开发与发布](dev-docs/development.md)。

```powershell
pnpm install
pnpm start
```

常用命令：

| 要做的事 | 命令 |
| --- | --- |
| 启动桌面程序（等同 `pnpm tauri dev`） | `pnpm start` |
| 浏览器试验台 | `pnpm dev` |
| 类型检查 | `pnpm check` |
| Rust 单元测试 | `pnpm test` |
| 本次改动相关的 UI 用例 | `pnpm test:ui -- <测试文件> --grep <用例名称>` |
| 打 Windows 安装包 | `pnpm package:windows` |
| 打 macOS 安装包 | `pnpm package:mac` |
| 发布到 GitHub | `publish.bat` |

UI 用例只跑本次修改涉及的场景，不跑全量。改到的页面要在 Apple、经典白色、VS Code 黑色下都测到相关面板，做法见 `dev-docs/development.md`。新弹窗要记入 `src/lib/lab/scenes.ts`，否则 `pnpm check` 会失败。

### 分支、提交与发布

- `feat/dev`：日常开发分支，功能和修复都提交到这里。
- `release`：发布分支，只放发布提交和 `latest.json`，受 GitHub 规则集保护，只有仓库所有者能直接推送。
- 协作者从 `feat/dev` 开分支，向 `feat/dev` 提 Pull Request。仓库默认分支是 `release`，base 要手动改成 `feat/dev`。
- 发布在 `feat/dev` 上运行 `publish.bat`：提交版本号、合并进 `release`、打包上传，再回到 `feat/dev`。

提交主题写成 `type: 描述`，类型有 `feat`、`fix`、`docs`、`art`、`style`、`refactor`、`test`、`chore`、`perf`、`revert`。输入框里写 `fix: 修复登录` 时类型会自动移到左侧选择器，中文冒号也认。

### 更多文档

- [功能介绍页](docs/index.html)（[在线版](https://zhoujun2303.github.io/Gitnuro/)）：带截图的功能介绍，支持中英文切换。
- [开发与发布](dev-docs/development.md)：环境准备、测试、试验台、打包、发布流程和完整快捷键表。
- 快捷键：在功能介绍页的[快捷键](https://zhoujun2303.github.io/Gitnuro/#shortcuts)一节，或开发文档的“窗口快捷键”。

### 许可证

AweGit 基于 Gitnuro 修改，以 GNU GPL v3 发布。详见 [NOTICE](NOTICE) 和 [LICENSE](LICENSE)。

---

## English

AweGit is a Git client for Windows and macOS. The interface is built with Tauri 2 and SvelteKit; the backend is Rust. Status is read with gitoxide, while diffs, history, and write operations go through the local `git`.

### Features

- **Workspaces and tabs**: give each source folder an alias such as Work or Personal, and clone or open from that root. A workspace remembers its repositories, open tabs, and selected tab. Tabs can be renamed, colored, laid out vertically, and reopened after closing; the title bar can show the workspace name.
- **Local experiment isolation**: a `.fakeignore` at the repository root uses `.gitignore` syntax to hide local files from the change lists without changing Git's own ignore rules. Stage-all and commit move matching staged files back out, so they are not committed by accident. Conflicts stay visible.
- **Changes and commits**: split diffs with syntax highlighting, inline change marks, whitespace display or ignore, context lines, and wrapping. Stage, discard, or copy a hunk. The subject must read `type: description`. AI can generate a short or long message, and the same box supports commit-and-push, amend, sign-off, signing, and skipping hooks. The Staged header shows the total commit size; Preferences can cap the whole commit and each file, and an exclamation opens the details when a cap is exceeded.
- **History and diffs**: follow the current branch, all branches, or a custom set of branches with individual toggles and one-click clearing. Ahead/behind, missing remote, and unpushed markers. Search commits by message or content. Open file history, blame, reflog, and any revision of a file. Commit stats and mailmap. File history and commit details display before/after images directly; working-tree image diffs support side by side, swipe, onion skin, and pixel difference. `.xlsx`, `.xls`, `.xlsb`, and `.ods` workbooks are compared cell by cell, with added, removed, and changed cells marked side by side; switch sheets, jump between changed cells, or show one version alone. Sidebar tags run newest first, with directory groups sorted by their latest tag.
- **Patches and refs.** Right-click in history to export one commit or an inclusive range to a single `.patch` file. It includes binary changes and skips merge commits. The Repository menu imports a patch from a file or pasted text. Apply it to the work tree and index or create commits with their original authors and messages. Right-click a remote in the sidebar to edit its fetch and push refspecs. Right-click Push to select branches or tags and optionally set upstreams for the selected branches.
- **Merge and conflicts**: theirs and ours sit side by side. Pick one side, or both to combine them in order; a selection of conflict files can take the same side together. The full-file conflict preview is off by default and can be turned on under Preferences → Diff, so a large file does not stall the window. The built-in merge opens in a movable, resizable window that remembers its position, size, and maximized state across restarts. Closing or switching files protects unapplied choices and drafts; a failed save keeps them available for retry. External merge tools are also supported. A dirty work tree is stashed first. Resolve stays unavailable while a conflict is unpicked. When files conflict, the changes bar has an animated AI resolve button; after confirmation, tasks are built by conflict type and handed to an installed agent CLI or desktop app, which edits and stages the files without committing. Right-click a local branch, a remote branch, or a worktree and choose AI merge. The confirmation shows the prompt and the source and target branches, which can be changed, then launches a detected agent desktop or terminal CLI to resolve the merge. AweGit saves long prompts as UTF-8 Markdown and gives the CLI or desktop app the file path. Desktop users can also paste short prompts or the path to a long prompt from the clipboard.
- **Operation pipeline**: when an operation stops on unresolved conflicts, a read-only pipeline window opens. A timeline shows save-local-edits, fetch, integrate, restore, and finish stages with their commits, files, commands, and timing. The log lives in the repository's Git directory and supports interrupted recovery, repeated-conflict links, and later-step prediction. Auto-open and close-after-resolve can be turned off in preferences.
- **Remotes and hosting**: fetch, pull, and push remember prune, tag, and rebase options. Push uses `--force-with-lease` by default. A commit can push immediately, and a new tag can go with it. Killer push pulls and retries once when new remote commits reject a push, aborting and restoring the work tree on conflict; the push icon turns solid while it is on. The Accounts page in preferences picks the signed-in account for each remote host, including common forges and self-hosted servers. Adding or editing a remote address shows the synced account that URL will use. Sign in with the system browser, or paste a token and test the connection. Alibaba Cloud git uses codeup.aliyun.com, and sign-in opens account.aliyun.com. SSH remotes still use keys. Notifications and pull requests live in the window. HTTP/SOCKS proxies, certificates, and SSL verification stay on the Network page.
- **Repository tools**: the File menu clones, opens, or creates a repository, and clone runs in the background. Also Git Flow, interactive rebase, cherry-pick, revert, squash, soft/mixed/hard reset, and bisect. Stash selected files or grow a branch from a stash. Submodules, LFS locking, and batch deletion of merged branches. Custom commands can be shared or limited to one repository and can ask for a value. SSH config, the terminal, and the file manager open from the repository menu. AgentGUI on a project tab opens a detected agent desktop on that repository.
- **Worktrees** are available in the sidebar. Check out an existing branch, create a branch from a ref, or check out a commit with a detached HEAD. Right-click a worktree to view its history, compare commits and files, or open it in an app tab, terminal, file manager, or editor. Review local changes and save detached commits to a branch before removing a checkout. The worktree manager also supports locking, moving, repairing links, and previewing entries before pruning.
- **Window and experience**: history, file contents, and merge can each open in their own window. Quick launch searches commands and files. The command log separates your actions, background work, errors, and notices. A file held by another program is reported with its process name and PID plus recovery steps. Updates can download and silently install a package. Fork settings can be imported. Choose Chinese, English, or the system language, and Apple Liquid Glass (default), Classic White, VS Code Dark, or follow the system; appearance changes also reach independent windows.
- **Fonts**: Preferences → Fonts has separate interface and code fonts, sizes, weights, live Chinese/English/code previews, and a default reset. Browse the Google Fonts website, paste a family name or specimen link, and download once it is recognized as available, or choose a common preset. Downloads show a progress bar, percentage, and received size, with save locations and an open-folder button. Fonts download on request and stay cached offline without adding font resources to the installer.

### Download and install

Packages are published on [GitHub Releases](https://github.com/ZhouJun2303/Gitnuro/releases). The version manifest is `latest.json` at the root of the `release` branch.

- **Windows**: the NSIS `AweGit_<version>_x64-setup.exe` and an MSI. The installer bundles MinGit 2.56.0, so no separate Git installation is needed.
- **macOS**: the disk image is under `target/release/bundle` or on Releases. macOS uses the system Git and does not bundle MinGit. Without a Developer ID the build is unsigned and not notarized, so macOS asks you to allow it in System Settings.

Settings live at `%APPDATA%\AweGit\settings.json` on Windows and `~/Library/Application Support/AweGit/settings.json` on macOS. API keys, proxy passwords, and per-platform tokens go to the OS credential store, leaving those fields empty in the file.

### Quick start

Node.js, pnpm, and a Rust toolchain are required. Windows PATH, WinLibs, and toolchain details are in [Development and release](dev-docs/development.md) (Chinese).

```powershell
pnpm install
pnpm start
```

Common commands:

| What you want | Command |
| --- | --- |
| Start the desktop app (same as `pnpm tauri dev`) | `pnpm start` |
| Browser lab | `pnpm dev` |
| Type check | `pnpm check` |
| Rust unit tests | `pnpm test` |
| UI tests related to this change | `pnpm test:ui -- <spec file> --grep <test name>` |
| Build the Windows installers | `pnpm package:windows` |
| Build the macOS package | `pnpm package:mac` |
| Publish to GitHub | `publish.bat` |

UI tests run only the scenes touched by the change, never the full set. A changed page is tested in Apple Liquid Glass, classic light, and VS Code dark, down to the panels that changed. The commands are in `dev-docs/development.md`. A new dialog must be added to `src/lib/lab/scenes.ts`, or `pnpm check` fails.

### Branches, commits, and releases

- `feat/dev` is the daily branch for features and fixes.
- `release` holds release commits and `latest.json`. It is protected, and only the repository owner can push to it directly.
- Contributors branch from `feat/dev` and open pull requests against `feat/dev`. The repository default branch is `release`, so the base must be changed by hand.
- Run `publish.bat` on `feat/dev` to commit the version, merge into `release`, build, upload, and return to `feat/dev`.

Subjects read `type: description`, with types `feat`, `fix`, `docs`, `art`, `style`, `refactor`, `test`, `chore`, `perf`, and `revert`. Typing `fix: repair login` moves `fix` into the selector on the left; a full-width colon works too.

### More documentation

- [Feature guide](docs/index.html) ([online](https://zhoujun2303.github.io/Gitnuro/)): screenshots and feature notes, with a Chinese/English switch.
- [Development and release](dev-docs/development.md): environment, tests, lab, packaging, publishing, and the full shortcut table (Chinese).
- Shortcuts: the [shortcuts section](https://zhoujun2303.github.io/Gitnuro/#shortcuts) of the feature guide, or "窗口快捷键" in the development doc.

### License

AweGit is based on Gitnuro and released under the GNU GPL v3. See [NOTICE](NOTICE) and [LICENSE](LICENSE).

---

[回到顶部](#awegit) · [Back to top](#awegit)
