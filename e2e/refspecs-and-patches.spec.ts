import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync } from "node:fs";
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

async function openRepo(page: Page, theme: "apple" | "light" | "dark") {
  test.setTimeout(90_000);
  // Windows Git processes can outlive the page that started them.
  const fixture = mkdtempSync(resolve(".lab/refspecs-patches-ui-"));
  const repo = join(fixture, "work");
  const remote = join(fixture, "remote.git");
  cpSync(seed, repo, { recursive: true });
  mkdirSync(remote);
  git(remote, "init", "--bare", "--initial-branch=main");
  git(repo, "remote", "set-url", "origin", pathToFileURL(remote).href);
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
