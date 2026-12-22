import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, test, type Page } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const seed = resolve(".lab/repos/refspecs-patches");
const patch = resolve(".lab/saved/commits.patch");
const fetchRefspec = "+refs/heads/*:refs/remotes/origin/*";

function git(path: string, ...args: string[]) {
  return execFileSync("git", args, {
    cwd: path, encoding: "utf8", windowsHide: true,
    env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: resolve(".lab/gitconfig") },
  }).trim();
}

test.beforeAll(async ({ request }) => {
  const response = await request.post("/__lab/invoke", {
    data: { cmd: "lab_restore", args: { name: "refspecs-patches" } },
  });
  const result = await response.json();
  expect(result.ok, result.error).toBe(true);
});

async function openRepo(page: Page, theme: "apple" | "light" | "dark", prepare?: (repo: string) => void) {
  test.setTimeout(90_000);
  // Windows Git processes can outlive the page that started them.
  const fixture = mkdtempSync(resolve(".lab/refspecs-patches-ui-"));
  const repo = join(fixture, "work");
  const remote = join(fixture, "remote.git");
  cpSync(seed, repo, { recursive: true });
  mkdirSync(remote);
  git(remote, "init", "--bare", "--initial-branch=main");
  git(repo, "remote", "set-url", "origin", pathToFileURL(remote).href);
  prepare?.(repo);
  await pinLabSettings(page, { fetchAutomatically: false, flowAutoOpen: false, statusInterval: 0 });
  await page.route("**/__lab/invoke", async (route) => {
    if (route.request().postDataJSON().cmd !== "lab_layout") return route.fallback();
    const response = await route.fetch();
    const payload = await response.json();
    payload.value["refspecs-patches"] = repo;
    await route.fulfill({ response, json: payload });
  });
  if (theme === "dark") await page.setViewportSize({ width: 960, height: 640 });
  await openLabScene(page, "refspecs-patches", ".commit-row[data-commit-id]", { theme, locale: "en" });
  return { repo, remote };
}

function menuItem(page: Page, name: string) {
  return page.getByRole("menuitem", { name, exact: true });
}

async function exportFilePatch(page: Page, label = "Export patch…") {
  const saved = page.waitForResponse((response) => response.url().endsWith("/__lab/invoke")
    && response.request().postDataJSON()?.cmd === "export_file_patch");
  await menuItem(page, label).click();
  const result = await (await saved).json();
  expect(result.ok, result.error).toBe(true);
  return readFileSync(resolve(".lab/saved/changes.patch"), "utf8");
}

async function dropFiles(page: Page, names: string[], text: string) {
  await page.evaluate(({ names, text }) => {
    const dataTransfer = new DataTransfer();
    for (const name of names) dataTransfer.items.add(new File([text], name));
    document.body.dispatchEvent(new DragEvent("drop", { dataTransfer, bubbles: true, cancelable: true }));
  }, { names, text });
}

function completeMutation(page: Page, action: string) {
  return page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "mutate" && body.args.request.action === action;
  }).then(async (response) => {
    const result = await response.json();
    expect(result.ok, result.error).toBe(true);
    return result.value;
  });
}

for (const theme of ["apple", "light", "dark"] as const) {
  test(`file patch export uses only the selected side and files (${theme})`, async ({ page }) => {
    const { repo } = await openRepo(page, theme, (path) => {
      writeFileSync(join(path, "readme.txt"), "staged\n");
      git(path, "add", "readme.txt");
      writeFileSync(join(path, "readme.txt"), "worktree\n");
      writeFileSync(join(path, "extra.bin"), Buffer.from([0, 255, 123]));
      writeFileSync(join(path, "notes.txt"), "unrelated\n");
    });
    const before = git(repo, "status", "--porcelain");
    await page.locator('[data-section="changes"]').click();
    await page.locator('.staged-pane .file-select[title="readme.txt"]').click({ button: "right" });
    const staged = await exportFilePatch(page);
    expect(staged).toContain("-base\n+staged");
    expect(staged).not.toContain("worktree");
    const file = page.locator('.unstaged-pane .file-select[title="readme.txt"]');
    await file.click();
    await page.locator('.unstaged-pane .file-select[title="extra.bin"]').click({ modifiers: ["Control"] });
    await file.click({ button: "right" });
    const work = await exportFilePatch(page, "Export 2 files as patch…");
    expect(work).toContain("-staged\n+worktree");
    expect(work).toContain("GIT binary patch");
    expect(work).not.toContain("notes.txt");
    expect(git(repo, "status", "--porcelain")).toBe(before);
  });

  test(`file patch from commit detail can be dropped, cancelled and applied (${theme})`, async ({ page }) => {
    const { repo } = await openRepo(page, theme);
    await page.locator('.patch-toggle:has(.patch-path[title="notes.txt"])').click({ button: "right" });
    const text = await exportFilePatch(page);
    expect(text).toContain("+patch notes");
    await page.locator('.sidebar .file-select[title^="inbox"]').dblclick();
    await expect(page.locator('.identity-branch[data-branch="inbox"]')).toBeVisible();
    const dialog = page.locator('[data-dialog="patch"]');
    await dropFiles(page, ["ignore.txt"], text);
    await expect(dialog).toHaveCount(0);
    await dropFiles(page, ["changes.DIFF"], text);
    await expect(dialog.locator(".patch-targets")).toContainText("notes.txt");
    expect(git(repo, "status", "--porcelain")).toBe("");
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    expect(git(repo, "status", "--porcelain")).toBe("");
    await page.locator(".menubar").getByRole("button", { name: "Repository", exact: true }).click();
    await menuItem(page, "Import patch…").click();
    await dropFiles(page, ["a.patch", "b.patch"], text);
    await expect(dialog.getByRole("alert")).toContainText("one patch file");
    await dropFiles(page, ["changes.patch"], text);
    await expect(dialog.locator(".patch-targets")).toContainText("notes.txt");
    const done = completeMutation(page, "applyPatch");
    await dialog.getByRole("button", { name: "Apply", exact: true }).click();
    expect(await done).toMatchObject({ outcome: "completed" });
    expect(git(repo, "diff", "--cached", "--name-only")).toBe("notes.txt");
    expect(git(repo, "show", ":notes.txt")).toBe("patch notes");
  });

  test(`partial clone shows the fetch URL and remote branch (${theme})`, async ({ page }) => {
    const { remote } = await openRepo(page, theme, (repo) => {
      git(repo, "config", "remote.origin.promisor", "true");
      git(repo, "config", "remote.origin.partialclonefilter", "blob:none");
      git(repo, "update-ref", "refs/remotes/origin/main", "HEAD");
      git(repo, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main");
    });
    const origin = page.locator(".sidebar").getByRole("button", { name: "origin", exact: true });
    await expect(origin).toHaveAttribute("title", pathToFileURL(remote).href);
    if (await origin.getAttribute("aria-expanded") === "false") await origin.click();
    await expect(page.locator('.sidebar .file-select[title="origin/main"]')).toBeVisible();
  });

  test(`remote refspec edits validate and retain both lists (${theme})`, async ({ page }) => {
    const { repo } = await openRepo(page, theme);
    await page.locator('.sidebar .file-select:has(.name:text-is("origin"))').click({ button: "right" });
    await menuItem(page, "Edit refspecs…").click();
    const dialog = page.locator('[data-dialog="remoteRefspecs"]');
    const fetch = dialog.getByLabel("Fetch refspecs");
    const push = dialog.getByLabel("Push refspecs");
    await expect(fetch).toHaveValue(fetchRefspec);
    const newFetch = `${fetchRefspec}\n^refs/heads/private/*`;
    await fetch.fill(newFetch);
    await push.fill("refs/heads/*:refs/heads/invalid");
    await dialog.getByRole("button", { name: "Save", exact: true }).click();
    await expect(dialog.getByRole("alert")).toContainText("invalid refspec");
    await expect(fetch).toHaveValue(newFetch);
    expect(git(repo, "config", "--get-all", "remote.origin.fetch")).toBe(fetchRefspec);
    const newPush = "refs/heads/main:refs/heads/published";
    await push.fill(newPush);
    await dialog.getByRole("button", { name: "Save", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    expect(git(repo, "config", "--get-all", "remote.origin.fetch").replaceAll("\r\n", "\n")).toBe(newFetch);
    expect(git(repo, "config", "--get-all", "remote.origin.push")).toBe(newPush);
  });

  test(`commit range exports to a patch file and imports as commits (${theme})`, async ({ page }) => {
    const { repo } = await openRepo(page, theme);
    const first = git(repo, "rev-parse", "HEAD~");
    const last = git(repo, "rev-parse", "HEAD");
    const firstRow = page.locator(`[data-commit-id="${first}"]`);
    const lastRow = page.locator(`[data-commit-id="${last}"]`);
    await lastRow.click();
    await firstRow.click({ modifiers: ["Shift"] });
    await firstRow.click({ button: "right" });
    await menuItem(page, "Export patch…").click();
    const exportDialog = page.locator('[data-dialog="exportPatch"]');
    await expect(exportDialog.getByLabel("First commit (inclusive)")).toHaveValue(first);
    await expect(exportDialog.getByLabel("Last commit (inclusive)")).toHaveValue(last);
    await exportDialog.getByRole("button", { name: "Save", exact: true }).click();
    await expect(exportDialog).toHaveCount(0);
    expect(readFileSync(patch, "utf8")).toContain("GIT binary patch");

    await page.locator('.sidebar .file-select[title^="inbox"]').dblclick();
    await expect.poll(() => git(repo, "branch", "--show-current")).toBe("inbox");
    await expect(page.locator('.identity-branch[data-branch="inbox"]')).toBeVisible();
    await page.locator(".menubar").getByRole("button", { name: "Repository", exact: true }).click();
    await menuItem(page, "Import patch…").click();
    const importDialog = page.locator('[data-dialog="patch"]');
    await importDialog.getByRole("button", { name: "Choose patch file…" }).click();
    await expect(importDialog.getByRole("button", { name: "Use patch text" })).toBeVisible();
    await importDialog.getByRole("checkbox", { name: "Create commits" }).check();
    const done = completeMutation(page, "importPatch");
    await importDialog.getByRole("button", { name: "Apply", exact: true }).click();
    expect(await done).toMatchObject({ outcome: "completed" });
    expect(git(repo, "rev-parse", "inbox^{tree}")).toBe(git(repo, "rev-parse", "main^{tree}"));
    expect(git(repo, "log", "-2", "--format=%s").split(/\r?\n/)).toEqual(["add patch notes", "add binary asset"]);
  });

  test(`branch and tag push sends only the checked refs (${theme})`, async ({ page }) => {
    const { repo, remote } = await openRepo(page, theme);
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.locator('.sidebar .file-select[title^="review"]').first().click({ button: "right" });
    await menuItem(page, "Push selected branches…").click();
    const dialog = page.locator('[data-dialog="pushRefs"]');
    await expect(dialog.getByRole("checkbox", { name: "review", exact: true })).toBeChecked();
    await expect(dialog.getByRole("searchbox")).toHaveAttribute("placeholder", "Search branches or tags");
    await dialog.getByRole("searchbox").fill("inbox");
    await dialog.getByRole("checkbox", { name: "inbox", exact: true }).check();
    await expect(dialog.getByText("Selected: 2", { exact: true })).toBeVisible();
    await dialog.getByRole("checkbox", { name: "Set upstream for selected branches" }).check();
    let done = completeMutation(page, "pushRefs");
    await dialog.getByRole("button", { name: "Push", exact: true }).click();
    expect(await done).toMatchObject({ outcome: "completed" });
    expect(git(remote, "for-each-ref", "--format=%(refname)").split(/\r?\n/)).toEqual([
      "refs/heads/inbox", "refs/heads/review",
    ]);
    expect(git(repo, "config", "branch.review.merge")).toBe("refs/heads/review");

    await page.locator('.chrome .tool-btn[title^="Push"]').click({ button: "right" });
    await menuItem(page, "Push selected tags…").click();
    await expect(dialog.getByRole("button", { name: "Push", exact: true })).toBeDisabled();
    await dialog.getByRole("checkbox", { name: "review", exact: true }).check();
    await dialog.getByRole("checkbox", { name: "v1.0", exact: true }).check();
    done = completeMutation(page, "pushRefs");
    await dialog.getByRole("button", { name: "Push", exact: true }).click();
    expect(await done).toMatchObject({ outcome: "completed" });
    expect(git(remote, "for-each-ref", "--format=%(refname)", "refs/tags").split(/\r?\n/)).toEqual([
      "refs/tags/review", "refs/tags/v1.0",
    ]);
    expect(errors).toEqual([]);
  });
}
