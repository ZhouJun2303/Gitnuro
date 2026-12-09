import { expect, test, type Page } from "@playwright/test";
import type { AgentDesktop, TerminalCli } from "../src/lib/status";
import { openLabScene, pinLabSettings } from "./helpers";

const commonTools = [
  { name: "Beyond Compare", path: "c:/program files/beyond compare 4/BCompare.exe", diffArgs: '"{left}" "{right}"', mergeArgs: '"{ours}" "{theirs}" "{base}" "{working}"' },
  { name: "WinMerge", path: "D:\\Portable Tools\\WinMergeU.exe", diffArgs: '"{left}" "{right}"', mergeArgs: '-e -u -o "{working}" "{ours}" "{base}" "{theirs}"' },
  { name: "Code Compare", path: "D:\\Tools\\CodeCompare.exe", diffArgs: '"{left}" "{right}"', mergeArgs: "" },
  { name: "Code Merge", path: "D:\\Tools\\CodeMerge.exe", diffArgs: "", mergeArgs: '-MF="{ours}" -BF="{base}" -TF="{theirs}" -RF="{working}"' },
];
const editors = [
  { name: "Visual Studio Code", path: "c:/program files/microsoft vs code/CODE.exe", args: '-g "{file}:{line}"' },
  { name: "Notepad++", path: "D:\\Portable Tools\\notepad++.exe", args: '-n{line} "{file}"' },
  { name: "Zed", path: "D:\\Tools\\Zed.exe", args: '"{file}:{line}"' },
];
const themes = [
  { name: "apple", locale: "zh" },
  { name: "light", locale: "zh" },
  { name: "dark", locale: "en" },
] as const;
type Kind = "diff" | "merge" | "editor";
type SavedTool = { id: string; name: string; path: string; args: string; extensions: string[]; fallback: boolean };

async function openTools(page: Page, kind: Kind, theme: typeof themes[number]) {
  await pinLabSettings(page, {});
  const scene = kind === "diff" ? "prefs-integration" : `prefs-integration-${kind}`;
  await page.goto(`/?scene=${scene}&theme=${theme.name}&locale=${theme.locale}`);
  await expect(page.locator(`[data-lab-scene="${scene}"]`)).toBeVisible();
  await expect(page.locator(".tool-tabs")).toHaveAttribute("data-tool-kind", kind);
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme.name);
}

for (const theme of themes) {
  test(`${theme.name}: project terminal menu uses only manually detected CLIs`, async ({ page }) => {
    const configured = [
      { id: "codex", name: "codex", path: "codex" },
      { id: "grok", name: "grok", path: "grok" },
      { id: "cursor-agent", name: "cursor-agent", path: "cursor-agent" },
      { id: "claude", name: "claude", path: "claude" },
    ];
    await pinLabSettings(page, { terminalClis: configured, terminalCliFound: null });
    let scans = 0;
    let fail = false;
    let finishDetection = () => {};
    const initialDetection = new Promise<void>((resolve) => { finishDetection = resolve; });
    let installed: Record<string, string> = { codex: "C:/bin/codex.cmd", grok: "C:/bin/grok.cmd", "cursor-agent": "C:/bin/cursor-agent.cmd" };
    let layout: { even: string } | undefined;
    const launches: Array<{ path: string; cli?: { id: string } }> = [];
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "detect_terminal_clis") {
        scans++;
        if (scans === 1) await initialDetection;
        return route.fulfill({ json: fail
          ? { ok: false, error: "CLI detection failed" }
          : { ok: true, value: installed } });
      }
      if (cmd === "open_terminal") {
        launches.push({ path: args.path, cli: args.cli });
        return route.fulfill({ json: args.cli?.id === "cursor-agent"
          ? { ok: false, error: "terminal-cli-missing" }
          : { ok: true, value: null } });
      }
      if (cmd === "lab_layout") {
        const response = await route.fetch();
        const payload = await response.json();
        layout = payload.value;
        return route.fulfill({ json: payload });
      }
      return route.fallback();
    });

    const tabScene = "tab-copy-path";
    const otherTab = page.locator(".chrome-tabs .tab", { hasText: "MyTest" });
    const menu = page.locator('[data-layer="menu"]');
    const terminal = menu.getByRole("menuitem", { name: /^(终端|Terminal)( ›)?$/ });
    const submenu = page.locator('[data-layer="submenu"]');
    const openTabs = async () => {
      await page.goto(`/?scene=${tabScene}&theme=${theme.name}&locale=${theme.locale}`);
      await expect(page.locator(`[data-lab-scene="${tabScene}"]`)).toBeVisible();
      await expect(otherTab).not.toHaveClass(/active/);
    };

    await openTabs();
    await otherTab.click({ button: "right" });
    await terminal.click();
    await expect.poll(() => launches[0]).toEqual({ path: layout!.even, cli: undefined });
    await expect(submenu).toHaveCount(0);
    expect(scans).toBe(0);

    await openTools(page, "diff", theme);
    const clis = page.getByRole("region", { name: /终端 CLI|Terminal CLIs/ });
    const detect = clis.getByRole("button", { name: /^(检测 CLI|Detect CLIs)$/ });
    await expect(clis.locator('[data-cli="codex"]')).toContainText(/未检测|Unchecked/);
    expect(scans).toBe(0);
    await detect.click();
    try {
      await expect(clis.getByRole("button", { name: /正在检测 CLI|Detecting CLIs/ })).toBeDisabled();
    } finally {
      finishDetection();
    }
    await expect(clis.locator('[data-cli="codex"]')).toContainText(/已找到|Found/);
    await expect(clis.locator('[data-cli="claude"]')).toContainText(/未找到|Missing/);
    await expect(detect).toBeEnabled();
    expect(scans).toBe(1);

    await openTabs();
    await otherTab.click({ button: "right" });
    await terminal.hover();
    await expect(submenu.getByRole("menuitem")).toHaveText([/打开终端|Open terminal/, "codex", "grok", "cursor-agent"]);
    await expect(submenu.locator(".agent-icon img")).toHaveCount(3);
    await expect(submenu.locator(".agent-kind-icon")).toHaveCount(1);
    await expect.poll(() => submenu.locator(".agent-icon img").first().evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
    await submenu.getByRole("menuitem", { name: "codex" }).click();
    await expect.poll(() => launches[1]).toEqual({ path: layout!.even, cli: configured[0] });
    await otherTab.click({ button: "right" });
    await terminal.hover();
    await submenu.getByRole("menuitem", { name: "cursor-agent" }).click();
    await expect.poll(() => launches[2]).toEqual({ path: layout!.even, cli: configured[2] });
    await expect(page.locator(".identity-branch")).toContainText(/找不到 cursor-agent|cursor-agent could not be found/);
    await otherTab.click({ button: "right" });
    await terminal.hover();
    await expect(submenu.getByRole("menuitem")).toHaveText([/打开终端|Open terminal/, "codex", "grok"]);
    expect(scans).toBe(1);

    fail = true;
    await openTools(page, "diff", theme);
    await detect.click();
    await expect(page.locator('[data-dialog="prefs"]').getByRole("alert")).toHaveText("CLI detection failed");
    await expect(detect).toBeEnabled();
    await expect(clis.locator('[data-cli="codex"]')).toContainText(/已找到|Found/);
    expect(scans).toBe(2);

    fail = false;
    installed = { claude: "C:/bin/claude.cmd" };
    await detect.click();
    await expect(clis.locator('[data-cli="claude"]')).toContainText(/已找到|Found/);
    await expect(detect).toBeEnabled();
    await openTabs();
    await otherTab.click({ button: "right" });
    await terminal.hover();
    await expect(submenu.getByRole("menuitem")).toHaveText([/打开终端|Open terminal/, "claude"]);
    expect(scans).toBe(3);
  });
}

for (const theme of themes) {
  test(`${theme.name}: AgentGUI menu lists only detected desktops`, async ({ page }) => {
    const configured = [
      { id: "claude-desktop", name: "Claude Desktop", url: "claude://code/new?folder={path}" },
      { id: "codex-desktop", name: "Codex Desktop", url: "codex://threads/new?path={path}" },
      { id: "workbuddy", name: "WorkBuddy", url: "workbuddy://file/{path}" },
      { id: "cursor", name: "Cursor", url: "cursor://file/{path}" },
    ];
    await pinLabSettings(page, { agentDesktops: configured, agentDesktopFound: null });
    let scans = 0;
    let finishDetection = () => {};
    const initialDetection = new Promise<void>((resolve) => { finishDetection = resolve; });
    let installed: Record<string, string> = {
      "claude-desktop": "url:claude://",
      cursor: "url:D:/MyExe/cursor/Cursor.exe",
    };
    let layout: { even: string } | undefined;
    const launches: Array<{ path: string; app?: { id: string }; found?: string }> = [];
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "detect_agent_desktops") {
        scans++;
        if (scans === 1) await initialDetection;
        return route.fulfill({ json: { ok: true, value: installed } });
      }
      if (cmd === "open_agent_desktop") {
        launches.push({ path: args.path, app: args.app, found: args.found });
        return route.fulfill({ json: args.app?.id === "cursor"
          ? { ok: false, error: "agent-desktop-missing" }
          : { ok: true, value: null } });
      }
      if (cmd === "lab_layout") {
        const response = await route.fetch();
        const payload = await response.json();
        layout = payload.value;
        return route.fulfill({ json: payload });
      }
      return route.fallback();
    });

    const tabScene = "tab-copy-path";
    const otherTab = page.locator(".chrome-tabs .tab", { hasText: "MyTest" });
    const menu = page.locator('[data-layer="menu"]');
    const agent = menu.getByRole("menuitem", { name: /^AgentGUI( ›)?$/ });
    const submenu = page.locator('[data-layer="submenu"]');
    const openTabs = async () => {
      await page.goto(`/?scene=${tabScene}&theme=${theme.name}&locale=${theme.locale}`);
      await expect(page.locator(`[data-lab-scene="${tabScene}"]`)).toBeVisible();
      await expect(otherTab).not.toHaveClass(/active/);
    };

    await openTabs();
    await otherTab.click({ button: "right" });
    await expect(menu.getByRole("menuitem", { name: /^(终端|Terminal)( ›)?$/ })).toBeVisible();
    await expect(menu.locator(".menu-main .agent-kind-icon")).toHaveCount(1);
    await expect(agent).toHaveCount(0);
    expect(scans).toBe(0);
    await page.keyboard.press("Escape");

    await page.goto(`/?scene=prefs-integration&theme=${theme.name}&locale=${theme.locale}`);
    await expect(page.locator('[data-lab-scene="prefs-integration"]')).toBeVisible();
    const desktops = page.getByRole("region", { name: /Agent 桌面|Agent desktops/ });
    const detect = desktops.getByRole("button", { name: /^(检测桌面端|Detect desktops)$/ });
    await expect(desktops.locator('[data-agent="claude-desktop"]')).toContainText(/未检测|Unchecked/);
    await expect(desktops.locator('[data-agent="codex-desktop"]')).toContainText(/未检测|Unchecked/);
    expect(scans).toBe(0);
    await detect.click();
    try {
      await expect(desktops.getByRole("button", { name: /正在检测桌面端|Detecting desktops/ })).toBeDisabled();
    } finally {
      finishDetection();
    }
    await expect(desktops.locator('[data-agent="claude-desktop"]')).toContainText(/已找到|Found/);
    await expect(desktops.locator('[data-agent="cursor"]')).toContainText(/已找到|Found/);
    await expect(desktops.locator('[data-agent="codex-desktop"]')).toContainText(/未找到|Missing/);
    await expect(desktops.locator('[data-agent="workbuddy"]')).toContainText(/未找到|Missing/);
    await expect(detect).toBeEnabled();
    expect(scans).toBe(1);

    await openTabs();
    await otherTab.click({ button: "right" });
    await agent.hover();
    await expect(submenu.getByRole("menuitem")).toHaveText(["Claude Desktop", "Cursor"]);
    await expect(submenu.locator(".agent-icon img")).toHaveCount(2);
    await expect(submenu.locator(".agent-icon-desktop")).toHaveCount(2);
    await submenu.getByRole("menuitem", { name: "Claude Desktop" }).click();
    await expect.poll(() => launches[0]).toEqual({ path: layout!.even, app: configured[0], found: "url:claude://" });
    await otherTab.click({ button: "right" });
    await agent.hover();
    await submenu.getByRole("menuitem", { name: "Cursor" }).click();
    await expect.poll(() => launches[1]).toEqual({ path: layout!.even, app: configured[3], found: "url:D:/MyExe/cursor/Cursor.exe" });
    await expect(page.locator(".identity-branch")).toContainText(/找不到 Cursor|Cursor could not be found/);
    await otherTab.click({ button: "right" });
    await agent.hover();
    await expect(submenu.getByRole("menuitem")).toHaveText(["Claude Desktop"]);
    expect(scans).toBe(1);
  });
}

for (const theme of themes) {
  test(`${theme.name}: independent agent profiles show actual paths and launch with their own settings`, async ({ page }) => {
    const desktop = { id: "codex-desktop", name: "Codex Desktop", url: "codex://threads/new?path={path}" };
    const cli = { id: "codex", name: "Codex CLI", path: "codex" };
    const installedDesktop = "C:/Program Files/WindowsApps/OpenAI.Codex/app/Codex.exe";
    const customDesktop = "D:/Portable Agents/Separate Codex Installation/Codex.exe";
    const installedCli = "C:/Users/Developer/AppData/Roaming/npm/codex.cmd";
    const desktopEnv = "AGENT_BASE_URL=https://desktop.example.invalid/v1\nAGENT_API_KEY=${DESKTOP_AGENT_KEY}";
    const cliEnv = "AGENT_BASE_URL=https://cli.example.invalid/v1\nAGENT_API_KEY=${CLI_AGENT_KEY}";
    let openedDesktop: AgentDesktop | undefined;
    let openedCli: TerminalCli | undefined;
    await pinLabSettings(page, { agentDesktops: [desktop], terminalClis: [cli], agentDesktopFound: null, terminalCliFound: null });
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      let value: Record<string, string> | null = null;
      if (cmd === "detect_agent_desktops") {
        value = Object.fromEntries((args.apps as AgentDesktop[]).map((app) => [app.id, app.path === customDesktop ? customDesktop : `url:${installedDesktop}`]));
      } else if (cmd === "detect_terminal_clis") {
        value = Object.fromEntries((args.clis as TerminalCli[]).filter((item) => item.path === "codex").map((item) => [item.id, installedCli]));
      } else if (cmd === "open_agent_desktop") {
        openedDesktop = args.app;
      } else if (cmd === "open_terminal") {
        openedCli = args.cli;
      } else {
        return route.fallback();
      }
      return route.fulfill({ json: { ok: true, value } });
    });

    if (theme.name === "dark") await page.setViewportSize({ width: 960, height: 640 });
    await openTools(page, "diff", theme);
    const desktops = page.getByRole("region", { name: /Agent 桌面|Agent desktops/ });
    const clis = page.getByRole("region", { name: /终端 CLI|Terminal CLIs/ });
    const configure = async (input: ReturnType<Page["locator"]>, value: string) => {
      await input.fill(value);
      await input.press("Tab");
    };

    await desktops.getByRole("button", { name: /^(添加桌面端|Add desktop)$/ }).click();
    const customApp = desktops.locator("[data-agent]").last();
    await configure(customApp.locator(".cli-name"), "Codex Desktop B");
    await customApp.locator("summary").click();
    await configure(customApp.getByRole("textbox", { name: /程序或启动脚本的完整路径|Full path to a program or launcher script/ }), customDesktop);
    await configure(customApp.getByRole("textbox", { name: /启动参数|Arguments/ }), "--folder\n{path}");
    await configure(customApp.getByRole("textbox", { name: /环境变量|Environment variables/ }), desktopEnv);
    await desktops.getByRole("button", { name: /^(检测桌面端|Detect desktops)$/ }).click();
    await expect(customApp.locator(".cli-location code")).toHaveText(customDesktop);
    await expect(desktops.locator('[data-agent="codex-desktop"] .cli-location code')).toHaveText(installedDesktop);

    await clis.getByRole("button", { name: /^(添加 CLI|Add CLI)$/ }).click();
    const customCli = clis.locator("[data-cli]").last();
    await configure(customCli.locator(".cli-name"), "Codex CLI B");
    await configure(customCli.locator(".cli-command"), "codex");
    await customCli.locator("summary").click();
    await configure(customCli.getByRole("textbox", { name: /启动参数|Arguments/ }), "--profile\nsecond profile");
    await configure(customCli.getByRole("textbox", { name: /环境变量|Environment variables/ }), cliEnv);
    const cliDetect = clis.getByRole("button", { name: /^(检测 CLI|Detect CLIs)$/ });
    await cliDetect.click();
    await expect(customCli.locator(".cli-location code")).toHaveText(installedCli);
    await expect(cliDetect).toBeEnabled();
    await configure(customCli.locator(".cli-name"), "Codex CLI Work");
    await expect(customCli.locator(".cli-location code")).toHaveText(installedCli);
    await page.locator('[data-dialog="prefs"]').getByRole("button", { name: /^(完成|Done)$/ }).click();

    const scene = "tab-copy-path";
    await page.goto(`/?scene=${scene}&theme=${theme.name}&locale=${theme.locale}`);
    await expect(page.locator(`[data-lab-scene="${scene}"]`)).toBeVisible();
    const project = page.locator(".chrome-tabs .tab", { hasText: "MyTest" });
    const menu = page.locator('[data-layer="menu"]');
    const submenu = page.locator('[data-layer="submenu"]');
    await project.click({ button: "right" });
    await menu.getByRole("menuitem", { name: /^AgentGUI( ›)?$/ }).press("ArrowRight");
    await expect(submenu.getByRole("menuitem")).toHaveText(["Codex Desktop", "Codex Desktop B"]);
    await submenu.getByRole("menuitem", { name: "Codex Desktop B" }).click();
    await expect.poll(() => openedDesktop).toMatchObject({ name: "Codex Desktop B", path: customDesktop, args: "--folder\n{path}", env: desktopEnv });
    await project.click({ button: "right" });
    await menu.getByRole("menuitem", { name: /^(终端|Terminal)( ›)?$/ }).press("ArrowRight");
    await expect(submenu.getByRole("menuitem")).toHaveText([/打开终端|Open terminal/, "Codex CLI", "Codex CLI Work"]);
    await submenu.getByRole("menuitem", { name: "Codex CLI Work" }).click();
    await expect.poll(() => openedCli).toMatchObject({ name: "Codex CLI Work", path: "codex", args: "--profile\nsecond profile", env: cliEnv });
  });
}

for (const theme of themes) {
  test(`${theme.name}: Agent switches persist and hide only disabled profiles`, async ({ page }) => {
    test.setTimeout(60_000);
    await pinLabSettings(page, {
      agentDesktops: [
        { id: "cursor", name: "Cursor", url: "cursor://file/{path}" },
        { id: "custom-desktop", name: "Cursor Work", url: "", path: "C:/lab/Cursor.exe" },
      ],
      agentDesktopFound: { cursor: "C:/lab/Cursor.exe", "custom-desktop": "C:/lab/Cursor.exe" },
      terminalClis: [
        { id: "codex", name: "Codex", path: "codex" },
        { id: "custom-cli", name: "Codex Work", path: "codex" },
      ],
      terminalCliFound: { codex: "C:/lab/codex.exe", "custom-cli": "C:/lab/codex.exe" },
    });
    const appearance = { theme: theme.name, locale: theme.locale };
    const prefs = page.locator('[data-dialog="prefs"]');
    const cursorRow = prefs.locator('[data-agent="cursor"]');
    const cliRow = prefs.locator('[data-cli="custom-cli"]');
    const cursor = cursorRow.getByRole("switch");
    const cli = cliRow.getByRole("switch");
    const done = prefs.getByRole("button", { name: /^(完成|Done)$/ });
    const project = page.locator(".chrome-tabs .tab", { hasText: "MyTest" });
    const menu = page.locator('[data-layer="menu"]');
    const submenu = page.locator('[data-layer="submenu"]');
    const showSubmenu = async (name: RegExp) => {
      await menu.getByRole("menuitem").filter({ hasText: name }).first().hover();
      return submenu.getByRole("menuitem");
    };

    await openTools(page, "diff", theme);
    await expect(cursorRow.locator(".agent-icon-desktop img")).toHaveCount(1);
    await expect(cliRow.locator(".agent-icon-cli img")).toHaveCount(1);
    await expect(cursor).toBeChecked();
    await expect(cli).toBeChecked();
    await cursor.uncheck();
    await cli.uncheck();
    await done.click();
    await expect(prefs).toHaveCount(0);

    await openLabScene(page, "tab-copy-path", ".chrome-tabs", appearance);
    await project.click({ button: "right" });
    const agentItems = await showSubmenu(/AgentGUI/);
    await expect(agentItems).toHaveText(["Cursor Work"]);
    await expect(await showSubmenu(/终端|Terminal/)).toHaveText([/打开终端|Open terminal/, "Codex"]);

    await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', appearance);
    const aiMerge = page.locator('[data-dialog="aiMerge"]');
    await expect(aiMerge.locator(".agent-tabs .agent-kind-icon")).toHaveCount(2);
    await aiMerge.getByRole("tab", { name: /Agent 桌面|Agent desktops/ }).click();
    await expect(aiMerge.getByRole("radio")).toHaveCount(1);
    await expect(aiMerge.getByRole("radio", { name: "Cursor Work" })).toBeChecked();
    await aiMerge.getByRole("tab", { name: /终端 CLI|Terminal CLIs/ }).click();
    await expect(aiMerge.getByRole("radio")).toHaveCount(1);
    await expect(aiMerge.getByRole("radio", { name: "Codex", exact: true })).toBeChecked();

    await openTools(page, "diff", theme);
    await expect(cursor).not.toBeChecked();
    await expect(cli).not.toBeChecked();
    await expect(cursorRow.locator(".cli-location code")).toHaveText("C:/lab/Cursor.exe");
    await expect(cliRow.locator(".cli-location code")).toHaveText("C:/lab/codex.exe");
    await cursor.check();
    await cli.check();
    await done.click();
    await expect(prefs).toHaveCount(0);

    await openLabScene(page, "tab-copy-path", ".chrome-tabs", appearance);
    await project.click({ button: "right" });
    const agentItems2 = await showSubmenu(/AgentGUI/);
    await expect(agentItems2).toHaveText(["Cursor", "Cursor Work"]);
    await expect(await showSubmenu(/终端|Terminal/)).toHaveText([/打开终端|Open terminal/, "Codex", "Codex Work"]);
  });
}

for (const theme of themes) {
  test.describe(theme.name, () => {
    for (const kind of ["diff", "merge", "editor"] as const) {
      test(`tool detection imports only selected ${kind} tools and preserves existing configuration`, async ({ page }) => {
        let saved: Record<string, any> | undefined;
        let scans = 0;
        await pinLabSettings(page, {});
        await page.route("**/__lab/invoke", async (route) => {
          const body = route.request().postDataJSON();
          if (body.cmd === "save_settings") saved = body.args.values;
          if (body.cmd === "common_tools" || body.cmd === "editor_tools") {
            scans += 1;
            return route.fulfill({ json: { ok: true, value: body.cmd === "editor_tools" ? editors : commonTools } });
          }
          return route.fallback();
        });
        await openTools(page, kind, theme);
        expect(scans).toBe(0);
        const existingCount = await page.locator(".tool-list > button").count();
        await page.locator(".tool-detect").click();
        const picker = page.locator('[data-dialog="editorImport"]');
        const expectedTitle = kind === "editor" ? /识别文本编辑工具|Detect Text Editors/ : kind === "diff" ? /识别外部差异工具|Detect External Diff Tools/ : /识别外部合并工具|Detect External Merge Tools/;
        await expect(picker.locator("h2")).toHaveText(expectedTitle);
        await expect(picker.locator(".editor-candidate")).toHaveCount(3);
        const existing = picker.locator(".editor-candidate").filter({ hasText: kind === "editor" ? "Visual Studio Code" : "Beyond Compare" }).locator("input");
        await expect(existing).toBeDisabled();
        await expect(existing).toBeChecked();
        const selectedName = kind === "editor" ? "Notepad++" : "WinMerge";
        const selected = picker.locator(".editor-candidate").filter({ hasText: selectedName }).locator("input");
        const submit = picker.locator('button[type="submit"]');
        await expect(submit).toBeDisabled();
        await selected.check();
        await picker.getByRole("button", { name: /重新识别|Detect again/ }).click();
        await expect.poll(() => scans).toBe(2);
        await expect(selected).toBeChecked();
        await expect(submit).toBeEnabled();
        await submit.click();
        await expect(page.locator(".tool-tabs")).toHaveAttribute("data-tool-kind", kind);
        await expect(page.locator(".tool-list > button")).toHaveCount(existingCount + 1);
        await expect(page.locator(".tool-list > button.on")).toContainText(selectedName);
        const key = `${kind}Tools`;
        await expect.poll(() => saved?.[key]?.length).toBe(existingCount + 1);
        const imported = (saved![key] as SavedTool[]).find((tool) => tool.name === selectedName)!;
        expect(imported.path).toBe(kind === "editor" ? editors[1].path : commonTools[1].path);
        expect(imported.args).toBe(kind === "editor" ? editors[1].args : kind === "diff" ? commonTools[1].diffArgs : commonTools[1].mergeArgs);
        expect(imported.extensions).toEqual([]);
        expect(imported.fallback).toBe(false);
        for (const other of ["diff", "merge", "editor"] as const) {
          const list = saved![`${other}Tools`] as SavedTool[];
          expect(list.filter((tool) => tool.fallback)).toHaveLength(1);
          if (other !== "editor") expect(list.find((tool) => tool.id === `lab-${other}-xlsx`)?.extensions).toEqual(["xlsx", "xls"]);
          if (other !== kind) expect(list.some((tool) => tool.path === imported.path)).toBe(false);
        }
        if (kind !== "editor") {
          expect(saved![`${kind}ToolPath`]).toBe("C:\\Program Files\\Beyond Compare 4\\BCompare.exe");
          expect(saved![`${kind}Tool`]).toContain("BCompare.exe");
        }
        await page.locator(".tool-detect").click();
        const added = picker.locator(".editor-candidate").filter({ hasText: selectedName }).locator("input");
        await expect(added).toBeChecked();
        await expect(added).toBeDisabled();
        await expect(picker.locator('button[type="submit"]')).toBeDisabled();
        await page.keyboard.press("Escape");
        await expect(page.locator(".tool-tabs")).toHaveAttribute("data-tool-kind", kind);
        await expect(page.locator(".tool-list > button")).toHaveCount(existingCount + 1);
        if (kind !== "editor") {
          await page.locator(".tool-import").click();
          await expect(page.locator('[data-layer="menu"]')).toContainText(/Fork/);
        }
      });
    }

    test("tool detection can retry failures and empty results without saving", async ({ page }) => {
      let scans = 0;
      let saves = 0;
      await pinLabSettings(page, {});
      await page.route("**/__lab/invoke", async (route) => {
        const body = route.request().postDataJSON();
        if (body.cmd === "save_settings") saves += 1;
        if (body.cmd === "common_tools") {
          scans += 1;
          return route.fulfill({ json: scans === 1 ? { ok: false, error: "Detection unavailable" } : { ok: true, value: [] } });
        }
        return route.fallback();
      });
      await openTools(page, "merge", theme);
      const initialSaves = saves;
      await page.locator(".tool-detect").click();
      const picker = page.locator('[data-dialog="editorImport"]');
      await expect(picker.getByRole("alert")).toHaveText("Detection unavailable");
      await picker.getByRole("button", { name: /重新识别|Detect again/ }).click();
      await expect(picker).toContainText(/未找到已安装的工具|No installed tools found/);
      await expect(picker.getByRole("alert")).toHaveCount(0);
      await expect(picker.locator('button[type="submit"]')).toBeDisabled();
      await picker.locator(".dialog-close").click();
      await expect(page.locator(".tool-tabs")).toHaveAttribute("data-tool-kind", "merge");
      expect(scans).toBe(2);
      expect(saves).toBe(initialSaves);
    });

    test("tool detection ignores a late result after closing and switching kinds", async ({ page }) => {
      let finishOld!: () => void;
      const held = new Promise<void>((resolve) => { finishOld = resolve; });
      let oldFinished!: () => void;
      const finished = new Promise<void>((resolve) => { oldFinished = resolve; });
      let scans = 0;
      await pinLabSettings(page, {});
      await page.route("**/__lab/invoke", async (route) => {
        if (route.request().postDataJSON().cmd !== "common_tools") return route.fallback();
        scans += 1;
        if (scans === 1) {
          await held;
          await route.fulfill({ json: { ok: true, value: [{ ...commonTools[1], name: "Old diff tool" }] } });
          oldFinished();
          return;
        }
        return route.fulfill({ json: { ok: true, value: [{ ...commonTools[1], name: "New merge tool" }] } });
      });
      try {
        await openTools(page, "diff", theme);
        await page.locator(".tool-detect").click();
        const picker = page.locator('[data-dialog="editorImport"]');
        await expect.poll(() => scans).toBe(1);
        await expect(picker).toContainText(/正在识别|Detecting/);
        await picker.getByRole("button", { name: /取消|Cancel/, exact: true }).click();
        await page.locator(".tool-tabs button").nth(1).click();
        await page.locator(".tool-detect").click();
        await expect(picker.locator(".editor-candidate-name")).toHaveText("New merge tool");
        finishOld();
        await finished;
        await expect(picker.locator(".editor-candidate-name")).toHaveText("New merge tool");
        await expect(picker).not.toContainText("Old diff tool");
        await picker.locator(".dialog-close").click();
        await expect(page.locator(".tool-tabs")).toHaveAttribute("data-tool-kind", "merge");
      } finally { finishOld(); }
    });
  });
}
