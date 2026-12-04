# TODO

## 待处理

- [ ] 用户反馈 2.0.21 界面卡死。Issue 日志显示主线程和 WebView 事件循环最长阻塞 13.5 秒（本次日志内 WebView 约 12 秒、主线程 7.5 秒），阻塞时没有 Git 命令在跑，Killer 推送未开启；同一日志还有 `staged_sizes` 长路径失败、未跟踪图片 `cat-file -s` 失败和 `awegit-errors` 超出 localStorage 配额。需要完整 `awegit-release.log` 或复现操作确认卡死时正在渲染的内容。

- [ ] 在混合 DPI 的双屏环境复测原生窗口跨屏恢复，采集带身份验证的远端和在线 LFS 长尾。本轮通过了双屏均为 100% 时的窗口恢复，以及 Windows MSI 提取版的匿名 Fetch。 [本轮桌面和网络测量](dev-docs/fork-client-comparison.md#2026-11-27-状态刷新与自定义推送复测对照-b5510493)。

已完成事项见 Git 历史，不在此记录。
