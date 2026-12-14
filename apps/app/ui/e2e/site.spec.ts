import { readFileSync } from "node:fs";

import { expect, test, type Page } from "@playwright/test";

// The download page in site/, which GitHub Pages publishes. It's served here from a stand-in
// address, with a stand-in for GitHub's API, so nothing leaves the machine.
const SITE = "https://snappy.example/";
const DOWNLOADS = "https://downloads.example/";
const html = readFileSync(new URL("../../../../site/index.html", import.meta.url)).toString();
const ASSETS = [
  "Snappy-1.2.3-macos-universal.dmg",
  "Snappy-1.2.3-macos-universal.pkg",
  "Snappy-1.2.3-windows-x64-setup.exe",
  "Snappy-1.2.3-windows-x64.msi",
  "Snappy-1.2.3-windows-arm64-setup.exe",
  "Snappy-1.2.3-windows-arm64.msi",
  "snappy-app_1.2.3_amd64.deb",
  "snappy-app_1.2.3_arm64.deb",
  "snappy-app-1.2.3-1.x86_64.rpm",
  "snappy-app-1.2.3-1.aarch64.rpm",
  "snappy-app-1.2.3-linux-x86_64.tar.gz",
  "snappy-app-1.2.3-linux-aarch64.tar.gz",
];

const CHROME_ON_LINUX =
  "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SAFARI_ON_A_MAC =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

/** What the page can learn about the visitor's computer. */
interface Visitor {
  userAgent: string;
  platform: string;
  maxTouchPoints: number;
  /** Chromium's client hints; other browsers have none. */
  hints?: { platform: string; architecture: string; bitness: string };
}

async function visit(page: Page, visitor: Visitor) {
  await page.addInitScript((visitor) => {
    const define = (name: string, value: unknown) =>
      Object.defineProperty(Navigator.prototype, name, { configurable: true, get: () => value });
    define("userAgent", visitor.userAgent);
    define("platform", visitor.platform);
    define("maxTouchPoints", visitor.maxTouchPoints);
    const hints = visitor.hints;
    define(
      "userAgentData",
      hints && {
        platform: hints.platform,
        getHighEntropyValues: () =>
          Promise.resolve({ architecture: hints.architecture, bitness: hints.bitness }),
      },
    );
  }, visitor);
  await page.route("**/*", (route) => {
    const url = route.request().url();
    if (url === SITE) return route.fulfill({ contentType: "text/html", body: html });
    if (url === "https://api.github.com/repos/farhadzaidi/snappy/releases/latest") {
      return route.fulfill({
        headers: { "Access-Control-Allow-Origin": "*" },
        json: { assets: ASSETS.map((name) => ({ name, browser_download_url: DOWNLOADS + name })) },
      });
    }
    return route.fulfill({ status: 404 });
  });
  await page.goto(SITE);
}

const selectedTab = (page: Page) => page.getByRole("tab", { selected: true });
const download = (page: Page, name: string) => page.getByRole("link", { name });
const linuxCommand = (page: Page) => page.locator("#linux-command");

test("Chromium on an Arm Linux PC is offered the aarch64 packages, though it says x86_64", async ({
  page,
}) => {
  await visit(page, {
    userAgent: CHROME_ON_LINUX,
    platform: "Linux x86_64",
    maxTouchPoints: 0,
    hints: { platform: "Linux", architecture: "arm", bitness: "64" },
  });
  await expect(selectedTab(page)).toHaveText("Linux");
  await expect(download(page, "Download .deb")).toHaveAttribute(
    "href",
    `${DOWNLOADS}snappy-app_1.2.3_arm64.deb`,
  );
  await expect(linuxCommand(page)).toHaveText("sudo apt install ~/Downloads/snappy-app_1.2.3_arm64.deb");
  await page.getByRole("radio", { name: "Fedora / openSUSE" }).click();
  await expect(download(page, "Download .rpm")).toHaveAttribute(
    "href",
    `${DOWNLOADS}snappy-app-1.2.3-1.aarch64.rpm`,
  );
  await expect(linuxCommand(page)).toHaveText("sudo dnf install ~/Downloads/snappy-app-1.2.3-1.aarch64.rpm");
  await page.getByRole("radio", { name: "Other" }).click();
  await expect(download(page, "Download .tar.gz")).toHaveAttribute(
    "href",
    `${DOWNLOADS}snappy-app-1.2.3-linux-aarch64.tar.gz`,
  );
  await expect(linuxCommand(page)).toHaveText(
    "tar -xzf ~/Downloads/snappy-app-1.2.3-linux-aarch64.tar.gz -C ~/.local --strip-components=2",
  );
});

test("Fedora's Firefox starts on the .rpm", async ({ page }) => {
  await visit(page, {
    userAgent: "Mozilla/5.0 (X11; Fedora; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
    platform: "Linux x86_64",
    maxTouchPoints: 0,
  });
  await expect(page.getByRole("radio", { name: "Fedora / openSUSE" })).toBeChecked();
  await expect(download(page, "Download .rpm")).toHaveAttribute(
    "href",
    `${DOWNLOADS}snappy-app-1.2.3-1.x86_64.rpm`,
  );
});

test("the one-line install follows the tab: the shell script, or PowerShell on Windows", async ({ page }) => {
  await visit(page, { userAgent: SAFARI_ON_A_MAC, platform: "MacIntel", maxTouchPoints: 0 });
  const oneLine = page.locator("#oneline-command");
  await expect(oneLine).toHaveText(
    "curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/install.sh | sh",
  );
  await page.getByRole("tab", { name: "Windows" }).click();
  await expect(oneLine).toHaveText(
    "irm https://github.com/farhadzaidi/snappy/releases/latest/download/install.ps1 | iex",
  );
  await page.getByRole("tab", { name: "Linux" }).click();
  await expect(oneLine).toHaveText(
    "curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/install.sh | sh",
  );
});

test("Chromium on an x86_64 Linux PC is offered the x86_64 packages", async ({ page }) => {
  await visit(page, {
    userAgent: CHROME_ON_LINUX,
    platform: "Linux x86_64",
    maxTouchPoints: 0,
    hints: { platform: "Linux", architecture: "x86", bitness: "64" },
  });
  await expect(selectedTab(page)).toHaveText("Linux");
  await expect(download(page, "Download .deb")).toHaveAttribute(
    "href",
    `${DOWNLOADS}snappy-app_1.2.3_amd64.deb`,
  );
});

test("a browser without client hints on an Arm Linux PC is offered the aarch64 packages", async ({
  page,
}) => {
  await visit(page, {
    userAgent: "Mozilla/5.0 (X11; Linux aarch64; rv:133.0) Gecko/20100101 Firefox/133.0",
    platform: "Linux aarch64",
    maxTouchPoints: 0,
  });
  await expect(selectedTab(page)).toHaveText("Linux");
  await expect(download(page, "Download .deb")).toHaveAttribute(
    "href",
    `${DOWNLOADS}snappy-app_1.2.3_arm64.deb`,
  );
});

test("Windows on Arm is offered the Arm64 setup program first", async ({ page }) => {
  await visit(page, {
    userAgent:
      "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
    platform: "Win32",
    maxTouchPoints: 0,
    hints: { platform: "Windows", architecture: "arm", bitness: "64" },
  });
  await expect(selectedTab(page)).toHaveText("Windows");
  await expect(download(page, "Download for Windows")).toHaveAttribute(
    "href",
    `${DOWNLOADS}Snappy-1.2.3-windows-arm64-setup.exe`,
  );
});

test("a Mac is offered the Mac download, with no note about the device", async ({ page }) => {
  await visit(page, { userAgent: SAFARI_ON_A_MAC, platform: "MacIntel", maxTouchPoints: 0 });
  await expect(selectedTab(page)).toHaveText("macOS");
  await expect(download(page, "Download for macOS")).toHaveAttribute(
    "href",
    `${DOWNLOADS}Snappy-1.2.3-macos-universal.dmg`,
  );
  await expect(page.locator("#device-note")).toBeHidden();
});

test("an iPad, which asks for the desktop site as a Mac, is told Snappy is for computers", async ({
  page,
}) => {
  await visit(page, { userAgent: SAFARI_ON_A_MAC, platform: "MacIntel", maxTouchPoints: 5 });
  await expect(page.locator("#device-note")).toBeVisible();
  await expect(page.locator("#device-note")).toHaveText(
    "Snappy runs on Mac, Windows, and Linux computers. Open this page on one to download it.",
  );
});

test("a phone is told Snappy is for computers", async ({ page }) => {
  await visit(page, {
    userAgent:
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
    platform: "iPhone",
    maxTouchPoints: 5,
  });
  await expect(page.locator("#device-note")).toBeVisible();
});
