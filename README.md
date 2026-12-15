# AweGit

AweGit 是 Windows 和 macOS 上的 Git 客户端，基于 Gitnuro 修改。界面用 Tauri 2 + SvelteKit，后端是 Rust；状态由 gitoxide 读取，差异、历史和写操作走本机 `git`。

**[功能介绍与截图](https://zhoujun2303.github.io/Gitnuro/) · [下载](https://github.com/ZhouJun2303/Gitnuro/releases) · [问题反馈](https://github.com/ZhouJun2303/Gitnuro/issues) · [中文](#中文) / [English](#english)**

[![历史视图](docs/screenshots/history.png)](https://zhoujun2303.github.io/Gitnuro/)

---

## 中文

### 摘要

工作区、差异、历史、合并和 Agent 在一个窗口里。文本、表格和二进制文件各有自己的差异视图；冲突可以手工解决，也可以交给已经装好的 Agent。完整功能、截图、快捷键和版本说明都在[功能介绍页](https://zhoujun2303.github.io/Gitnuro/)。

### 功能一览

| 方面 | 要点 |
| --- | --- |
| 工作区与标签 | 给源码目录起别名，按工作区记住仓库、标签和当前标签。 |
| 变更与提交 | 分栏差异、按块暂存，`type: 描述`，AI 说明和提交大小上限。 |
| 历史与差异 | 提交图、搜索、文件历史；图片、表格、二进制和累计差异各有视图。 |
| 仓库统计 | 可从「仓库 → 统计」或右键仓库标签页的「仓库信息 → 统计」进入。默认分析当前 HEAD 可达的全部非合并提交。按日期、作者和时区筛选，滑动时间轴对比两个本地仓库的月度趋势和严重加班月，查看提交热力图、功能模块、文件热点和参考 [code996](https://github.com/hellodigua/code996) 的作息分析。好工作指数和个人疲劳信号仅供参考。 |
| 合并与冲突 | 两侧合并、批量处理、流程窗口，AI 解决冲突和 AI 合并。 |
| 远程与托管 | 账号同步、按主机选账号、Killer 推送、补丁和 refspec。 |
| 仓库工具 | Git Flow、交互变基、重置、贮藏、子模块、LFS、工作树和自定义命令。 |
| 本地隔离 | [`.fakeignore`](https://zhoujun2303.github.io/Gitnuro/#fakeignore) 用 `.gitignore` 语法隐藏本地试验文件，全部暂存和提交前自动移出。 |
| 窗口与体验 | 多窗口、主题、字体、一键反馈和索引锁处理。 |

### 下载与安装

安装包发布在 [GitHub Releases](https://github.com/ZhouJun2303/Gitnuro/releases)，版本清单是 `release` 分支根目录的 `latest.json`。

- **Windows**：NSIS 的 `AweGit_2.1.6_x64-setup.exe` 和 `AweGit_2.1.6_x64_en-US.msi`。当前版本是 2.1.6，安装包自带 MinGit 2.56.0，日常操作不需要另装 Git。
- **macOS**：磁盘镜像在 `target/release/bundle` 或 Releases。使用系统 Git，不打包 MinGit；没有 Developer ID 签名时需要在系统设置中允许打开。
- 使用 LFS 仓库时请另装 Git LFS。生成 SSH 密钥需要 OpenSSH 的 `ssh-keygen`。AI 合并和 AI 解决冲突需要在「偏好设置 → 集成」检测已安装的 Agent。两项功能的内置提示词都会检查分发兼容性，已有自定义模板会保留。
- **设置**：Windows 在 `%APPDATA%\AweGit\settings.json`，macOS 在 `~/Library/Application Support/AweGit/settings.json`。API key、代理密码和各平台 token 放在系统凭据库。

### 开发

需要 Node.js、pnpm 和 Rust 工具链。环境、测试、试验台、打包和发布的完整说明见 [开发与发布](dev-docs/development.md)。

```powershell
pnpm install
pnpm start
```

| 要做的事 | 命令 |
| --- | --- |
| 启动桌面程序 | `pnpm start` |
| 浏览器试验台 | `pnpm dev` |
| 类型检查 | `pnpm check` |
| Rust 单元测试 | `pnpm test` |
| 本次改动相关的 UI 用例 | `pnpm test:ui -- <测试文件> --grep <用例名称>` |
| 打 Windows 安装包 | `pnpm package:windows` |
| 打 macOS 安装包 | `pnpm package:mac` |
| 发布到 GitHub | `publish.bat` |

### 分支与发布

- `feat/dev` 是日常开发分支，功能和修复提交到这里。
- `release` 只放发布提交和 `latest.json`，受 GitHub 规则集保护，只有仓库所有者能直接推送。
- 协作者从 `feat/dev` 开分支，向 `feat/dev` 提 Pull Request。仓库默认分支是 `release`，base 要手动改成 `feat/dev`。
- 在 `feat/dev` 上运行 `publish.bat`：提交版本号、合并进 `release`、打包上传，再回到 `feat/dev`。

提交主题写成 `type: 描述`，类型有 `feat`、`fix`、`docs`、`art`、`style`、`refactor`、`test`、`chore`、`perf`、`revert`。

### 文档

- [功能介绍页](https://zhoujun2303.github.io/Gitnuro/)：功能、截图、安装说明和完整快捷键。
- [开发与发布](dev-docs/development.md)：环境准备、测试、试验台、打包和发布流程。
- [许可证](LICENSE)：AweGit 基于 Gitnuro 修改，以 GNU GPL v3 发布，详见 [NOTICE](NOTICE)。

---

## English

AweGit is a Git client for Windows and macOS, based on Gitnuro. The interface is built with Tauri 2 and SvelteKit; the backend is Rust. Status is read with gitoxide, while diffs, history, and write operations go through the local `git`.

**[Feature guide and screenshots](https://zhoujun2303.github.io/Gitnuro/) · [Download](https://github.com/ZhouJun2303/Gitnuro/releases) · [Issues](https://github.com/ZhouJun2303/Gitnuro/issues) · [中文](#中文) / [English](#english)**

### Summary

Workspaces, diffs, history, merges, and agents live in one window. Text, spreadsheets, and binary files each have their own diff view; conflicts can be resolved by hand or handed to an installed agent. The complete feature guide, screenshots, shortcuts, and release notes are on the [feature guide](https://zhoujun2303.github.io/Gitnuro/).

### Features at a glance

| Area | Highlights |
| --- | --- |
| Workspaces and tabs | Root aliases, with repositories, tabs, and the selected tab remembered per workspace. |
| Changes and commits | Split diffs, hunk staging, `type: description`, AI messages, and commit size caps. |
| History and diffs | Graph, search, file history; images, spreadsheets, binaries, and cumulative diffs each get a view. |
| Statistics | Open Repository → Statistics or right-click a tab and select Repository info → Statistics. The panel includes all non-merge commits reachable from HEAD by default. Filter by date, author or UTC offset and slide along the timeline to compare monthly trends and overtime risk across two local repositories. Explore heatmaps, modules, file hotspots and work patterns based on [code996](https://github.com/hellodigua/code996). Schedule scores and individual fatigue signals are for reference only. |
| Merge and conflicts | Two-sided merges, batches, the pipeline window, AI conflict resolution, and AI merges. |
| Remotes and hosting | Account sync, per-host accounts, killer push, patches, and refspecs. |
| Repository tools | Git Flow, interactive rebase, reset, stash, submodules, LFS, worktrees, and custom commands. |
| Local isolation | [`.fakeignore`](https://zhoujun2303.github.io/Gitnuro/#fakeignore) hides local experiments with `.gitignore` syntax and peels them before stage-all and commit. |
| Window and experience | Separate windows, themes, fonts, one-click feedback, and index-lock recovery. |

### Download and install

Packages are published on [GitHub Releases](https://github.com/ZhouJun2303/Gitnuro/releases). The version manifest is `latest.json` at the root of the `release` branch.

- **Windows**: the NSIS `AweGit_2.1.6_x64-setup.exe` and `AweGit_2.1.6_x64_en-US.msi`. The current version is 2.1.6, and the installer bundles MinGit 2.56.0, so no separate Git installation is needed.
- **macOS**: the disk image is under `target/release/bundle` or on Releases. macOS uses the system Git and does not bundle MinGit. Without a Developer ID the build is unsigned, so macOS asks you to allow it in System Settings.
- Install Git LFS for repositories that use it. Generating SSH keys requires OpenSSH's `ssh-keygen`. For AI merge and conflict resolution, detect an installed agent in Preferences → Integration. Both built-in prompts ask the agent to check distribution compatibility. Existing custom templates are preserved.
- **Settings**: `%APPDATA%\AweGit\settings.json` on Windows and `~/Library/Application Support/AweGit/settings.json` on macOS. API keys, proxy passwords, and per-platform tokens go to the OS credential store.

### Development

Node.js, pnpm, and a Rust toolchain are required. Environment, tests, lab, packaging, and publishing are documented in [Development and release](dev-docs/development.md) (Chinese).

```powershell
pnpm install
pnpm start
```

| What you want | Command |
| --- | --- |
| Start the desktop app | `pnpm start` |
| Browser lab | `pnpm dev` |
| Type check | `pnpm check` |
| Rust unit tests | `pnpm test` |
| UI tests related to this change | `pnpm test:ui -- <spec file> --grep <test name>` |
| Build the Windows installers | `pnpm package:windows` |
| Build the macOS package | `pnpm package:mac` |
| Publish to GitHub | `publish.bat` |

### Branches and releases

- `feat/dev` is the daily branch for features and fixes.
- `release` holds release commits and `latest.json`. It is protected, and only the repository owner can push to it directly.
- Contributors branch from `feat/dev` and open pull requests against `feat/dev`. The repository default branch is `release`, so the base must be changed by hand.
- Run `publish.bat` on `feat/dev` to commit the version, merge into `release`, build, upload, and return to `feat/dev`.

Subjects read `type: description`, with types `feat`, `fix`, `docs`, `art`, `style`, `refactor`, `test`, `chore`, `perf`, and `revert`.

### Documentation

- [Feature guide](https://zhoujun2303.github.io/Gitnuro/): features, screenshots, installation, and the full shortcut table.
- [Development and release](dev-docs/development.md): environment, tests, lab, packaging, and publishing (Chinese).
- [License](LICENSE): AweGit is based on Gitnuro and released under the GNU GPL v3. See [NOTICE](NOTICE).

---

[回到顶部](#awegit) · [Back to top](#awegit)
