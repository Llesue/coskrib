/**
 * Browser end-to-end QA for Writer.
 *
 * Requirements:
 *   - a fresh Writer server running with an empty DATA_DIR
 *   - Playwright with Chromium installed (local or via PLAYWRIGHT_MODULE)
 *
 * Environment:
 *   E2E_BASE           base URL (default http://127.0.0.1:3000)
 *   E2E_SHOTS          screenshot directory (default ./screenshots)
 *   PLAYWRIGHT_MODULE  module specifier/path for Playwright (default "playwright")
 *   CHROME_PATH        optional explicit Chromium executable
 *   E2E_DEBUG_STACK    set to 1 to print pageerror stacks
 *   E2E_ADMIN_TOKEN    ADMIN_TOKEN configured on the test server (default e2e-admin-token)
 */
import fs from "node:fs";
import path from "node:path";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");

const BASE = process.env.E2E_BASE || "http://127.0.0.1:3000";
const ADMIN_TOKEN = process.env.E2E_ADMIN_TOKEN || "e2e-admin-token";
const SHOTS = process.env.E2E_SHOTS || "screenshots";
fs.mkdirSync(SHOTS, { recursive: true });

const browser = await chromium.launch({
  executablePath: process.env.CHROME_PATH || undefined,
  args: ["--no-sandbox"],
});
const problems = [];
const passes = [];

function step(message) {
  console.log(`\n▶ ${message}`);
}
function ok(condition, message) {
  if (!condition) throw new Error(`ASSERTION FAILED: ${message}`);
  passes.push(message);
  console.log(`  ✓ ${message}`);
}
function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function openMore(page) {
  await page.locator('button[aria-label="更多操作"]').click();
}

async function chooseMenu(page, pattern) {
  await page.getByRole("menuitem", { name: pattern }).click();
}

async function chooseDownload(page, pattern) {
  await openMore(page);
  await page.locator(".menu-sub-trigger").hover();
  await page.waitForSelector(".menu-download-submenu", { timeout: 3000 });
  await page.locator(".menu-download-submenu").getByRole("menuitem", { name: pattern }).click();
}

async function openSettings(page) {
  await openMore(page);
  await chooseMenu(page, /文章设置/);
}

async function newSession(name, viewport = { width: 1440, height: 960 }, extra = {}) {
  const screen = extra.screen ?? { width: viewport.width, height: viewport.height };
  const context = await browser.newContext({
    viewport,
    screen,
    locale: "zh-CN",
    acceptDownloads: true,
    ...extra,
  });
  const page = await context.newPage();
  page.on("console", (msg) => {
    if (msg.type() === "error" || msg.type() === "warning") {
      const text = msg.text();
      // Expected HTTP failures (wrong PIN -> 401, deleted article -> 404) are
      // handled in the UI; Chromium still logs them as resource errors.
      if (text.includes("Failed to load resource: the server responded with a status of 401")) return;
      if (text.includes("Failed to load resource: the server responded with a status of 404")) return;
      problems.push(`[${name}] console.${msg.type()}: ${text}`);
      console.log(`  ! [${name}] console.${msg.type()}: ${text.slice(0, 300)}`);
    }
  });
  page.on("pageerror", (err) => {
    problems.push(`[${name}] pageerror: ${err.message}`);
    console.log(`  ! [${name}] pageerror: ${err.message}`);
    if (process.env.E2E_DEBUG_STACK) console.log(err.stack);
  });
  return { context, page, name };
}

async function waitShellReady(page) {
  await page.waitForSelector(".ProseMirror", { timeout: 15000 });
  await page.waitForFunction(
    () => {
      const chip = document.querySelector(".chip-live");
      return chip && (chip.classList.contains("live-live") || chip.classList.contains("live-fallback"));
    },
    { timeout: 15000 },
  );
}

async function waitEditable(page, expected = true, timeout = 10000) {
  await page.waitForFunction(
    (value) => document.querySelector(".ProseMirror")?.getAttribute("contenteditable") === String(value),
    expected,
    { timeout },
  );
}

async function waitText(page, needle, timeout = 8000) {
  await page.waitForFunction(
    (text) => (document.querySelector(".ProseMirror")?.innerText || "").includes(text),
    needle,
    { timeout },
  );
}

async function editorText(page) {
  // Remote cursor widgets are ProseMirror decorations, not document content;
  // strip them before comparing client text.
  return page.evaluate(() => {
    const el = document.querySelector(".ProseMirror");
    if (!el) return "";
    const clone = el.cloneNode(true);
    clone.querySelectorAll(".remote-cursor, .remote-cursor-label, .ProseMirror-separator").forEach((n) => n.remove());
    return (clone.textContent || "").replace(/\u00a0/g, " ");
  });
}

async function editorHTML(page) {
  return page.locator(".ProseMirror").innerHTML();
}

async function blockSignature(page) {
  return page.evaluate(() => {
    const el = document.querySelector(".ProseMirror");
    if (!el) return [];
    const clone = el.cloneNode(true);
    clone
      .querySelectorAll(
        ".remote-cursor, .remote-cursor-label, .ProseMirror-separator, .ProseMirror-trailingBreak",
      )
      .forEach((node) => node.remove());
    return Array.from(clone.children).map((node) => `${node.tagName}:${node.textContent.slice(0, 24)}`);
  });
}

async function makePhoto(page, filePath) {
  await page.setViewportSize({ width: 640, height: 420 });
  await page.setContent(`<!doctype html><html><body style="margin:0;height:420px;background:linear-gradient(135deg,#f6c69c 0%,#e8815b 46%,#8b3a2a 100%);position:relative;overflow:hidden;font-family:Georgia,serif;color:#fff8ee">
    <div style="position:absolute;left:46px;top:44px;font-size:13px;letter-spacing:.22em;font-family:monospace;opacity:.85">A PHOTO FOR THE SHARED SHEET</div>
    <div style="position:absolute;left:44px;bottom:58px;font-size:66px;font-weight:700;letter-spacing:-.035em">Golden hour,<br/><em>shared live.</em></div>
    <div style="position:absolute;right:-60px;top:-60px;width:300px;height:300px;border-radius:50%;background:rgba(255,243,214,.32)"></div>
    <div style="position:absolute;right:80px;bottom:70px;width:120px;height:120px;border-radius:28px;border:2px solid rgba(255,248,238,.55);transform:rotate(12deg)"></div>
  </body></html>`);
  await page.screenshot({ path: filePath });
}

const owner = await newSession("owner");
const member = await newSession("member", { width: 1440, height: 960 }, { screen: { width: 1366, height: 768 } });
const photoHelper = await newSession("photo", { width: 1440, height: 960 }, { screen: { width: 1024, height: 768 } });

try {
  // =========================================================================
  step("1. /main loads, claim owner, live typing + concurrent merge + cursors");
  const photoPath = path.join(SHOTS, "e2e-photo.png");
  await makePhoto(photoHelper.page, photoPath);
  await photoHelper.context.close();

  await owner.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(owner.page);
  await owner.page.waitForFunction(() => document.querySelector(".editor-footer")?.innerText.includes("已自动保存"), { timeout: 5000 });
  ok((await owner.page.locator(".editor-footer").innerText()).includes("已自动保存"), "owner sees saved status");
  const claim = owner.page.getByRole("button", { name: /认领 Owner/ });
  await claim.click();
  await owner.page.waitForFunction(
    () => {
      const eyebrow = document.querySelector(".editor-eyebrow")?.textContent || "";
      return !document.querySelector(".chip-claim") && eyebrow.includes("公开");
    },
    { timeout: 6000 },
  );
  ok((await owner.page.locator('button[aria-label="复制链接"]').count()) === 1, "copy-link action is a top header button");
  await owner.page.locator('button[aria-label="更多操作"]').click();
  await owner.page.getByRole("menuitem", { name: /锁定编辑/ }).waitFor({ state: "visible" });
  await owner.page.getByRole("menuitem", { name: /文章设置/ }).waitFor({ state: "visible" });
  await sleep(260);
  const moreLabels = await owner.page.locator(".menu-content").first().getByRole("menuitem").allInnerTexts();
  const downloadTriggerText = await owner.page.locator(".menu-sub-trigger").innerText();
  const menuHeightBefore = (await owner.page.locator(".menu-content").first().boundingBox())?.height ?? 0;
  ok(
    moreLabels.some((label) => label.includes("个人设置")) &&
      moreLabels.some((label) => label.includes("成员管理")) &&
      downloadTriggerText.includes("下载") &&
      (await owner.page.locator(".menu-download-submenu").count()) === 0 &&
      !moreLabels.some((label) => /复制链接|查找文档/.test(label)) &&
      !moreLabels.some((label) => label.trim() === "评论"),
    "More menu hides copy/find/comments, renames 个人设置, adds 成员管理 and nests downloads under 下载",
  );
  await owner.page.locator(".menu-sub-trigger").hover();
  await owner.page.waitForSelector(".menu-download-submenu", { timeout: 3000 });
  await sleep(220);
  const subLabels = await owner.page.locator(".menu-download-submenu").getByRole("menuitem").allInnerTexts();
  const submenuInfo = await owner.page.evaluate(() => {
    const sub = document.querySelector(".menu-download-submenu")?.getBoundingClientRect();
    const main = document.querySelector(".menu-content")?.getBoundingClientRect();
    return {
      sub: sub ? { left: sub.left, right: sub.right, top: sub.top, bottom: sub.bottom } : null,
      main: main ? { left: main.left, right: main.right, top: main.top, bottom: main.bottom, height: main.height } : null,
      vw: window.innerWidth,
      vh: window.innerHeight,
    };
  });
  ok(
    subLabels.length === 5 &&
      ["Markdown", "纯文本", "网页", "PDF", "打包下载"].every((label) => subLabels.some((entry) => entry.includes(label))),
    "download submenu contains all five export actions",
  );
  ok(
    !!submenuInfo.sub &&
      !!submenuInfo.main &&
      Math.abs(submenuInfo.main.height - menuHeightBefore) <= 2 &&
      submenuInfo.sub.left >= 0 &&
      submenuInfo.sub.right <= submenuInfo.vw &&
      submenuInfo.sub.top >= 0 &&
      submenuInfo.sub.bottom <= submenuInfo.vh &&
      (submenuInfo.sub.right <= submenuInfo.main.left + 1 || submenuInfo.sub.left >= submenuInfo.main.right - 1),
    `download opens a collision-aware floating submenu without growing the main menu (${JSON.stringify(submenuInfo)})`,
  );
  await owner.page.keyboard.press("Escape");
  await owner.page.keyboard.press("Escape");
  await owner.page.keyboard.press("Escape");
  await owner.page.waitForFunction(() => !document.querySelector('.menu-content[data-state="open"]'), { timeout: 3000 });
  await owner.page.locator('button[aria-label="复制链接"]').click();
  await owner.page.waitForFunction(() => Array.from(document.querySelectorAll(".toast")).some((el) => el.textContent.includes("链接已复制")), { timeout: 4000 });
  ok(true, "top copy-link button copies the article URL and confirms with a toast");
  await owner.page.waitForFunction(() => document.querySelectorAll(".toast").length === 0, { timeout: 6000 });

  // Focus mode hides the header/toolbar and exits on Escape.
  await openMore(owner.page);
  await chooseMenu(owner.page, /专注模式/);
  await owner.page.waitForSelector(".workspace-shell.focus-mode", { timeout: 3000 });
  ok(await owner.page.locator(".site-header").isHidden(), "focus mode hides the page header");
  await owner.page.keyboard.press("Escape");
  await owner.page.waitForFunction(() => !document.querySelector(".workspace-shell.focus-mode"), { timeout: 3000 });
  ok(true, "Escape exits focus mode");

  await member.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(member.page);
  await waitEditable(member.page, true);
  const memberTitle = await member.page.locator(".presence-bar").getAttribute("title");
  const memberName = (memberTitle.match(/Anon\d{4}/) || [])[0];
  ok(!!memberName, `member has an Anon name (${memberName})`);
  const presenceAvatar = await owner.page.locator(".presence-avatar").first().evaluate((el) => ({
    text: el.textContent.trim(),
    radius: getComputedStyle(el).borderRadius,
  }));
  ok(
    /^\d{2}$/.test(presenceAvatar.text) && presenceAvatar.radius === "50%",
    `presence avatars use the two-digit anon number inside a circle (${presenceAvatar.text})`,
  );

  await owner.page.bringToFront();
  await owner.page.locator(".ProseMirror").click();
  await owner.page.keyboard.type("Hello! 这是我们一起写的共享文档。", { delay: 12 });
  await waitText(member.page, "这是我们一起写的共享文档");
  ok(true, "member sees owner's typing live without any send button");

  // Concurrent typing at the same end position.
  await owner.page.locator(".ProseMirror").click();
  await owner.page.keyboard.press("Control+End");
  await member.page.bringToFront();
  await member.page.locator(".ProseMirror").click();
  await member.page.keyboard.press("Control+End");
  await Promise.all([
    owner.page.keyboard.type("甲甲甲", { delay: 40 }),
    member.page.keyboard.type("乙乙乙", { delay: 40 }),
  ]);
  await sleep(900);
  const mergedOwner = await editorText(owner.page);
  const mergedMember = await editorText(member.page);
  const countChar = (value, ch) => value.split(ch).length - 1;
  ok(
    mergedOwner === mergedMember &&
      countChar(mergedOwner, "甲") === 3 &&
      countChar(mergedOwner, "乙") === 3,
    "concurrent typing at the same position interleaves safely: both clients converge with zero lost characters",
  );

  // Remote cursor label + typing presence.
  await member.page.bringToFront();
  await member.page.locator(".ProseMirror").click();
  await member.page.keyboard.press("Control+End");
  const typingPromise = member.page.keyboard.type(" 成员正在输入", { delay: 140 });
  await owner.page.waitForFunction(
    (name) => {
      const typing = document.querySelector(".presence-text.typing");
      return typing && typing.textContent.includes(name) && typing.textContent.includes("正在输入");
    },
    memberName,
    { timeout: 6000 },
  );
  ok(true, "owner sees '<Anon> 正在输入…' presence while member types");
  await owner.page.waitForFunction(() => document.querySelectorAll(".remote-cursor-label").length > 0, { timeout: 5000 });
  const label = await owner.page.locator(".remote-cursor-label").first().innerText();
  ok(label === memberName, `remote caret shows the member's Anon name (${label})`);
  const activeOpacity = await owner.page.evaluate(() => {
    const labelEl = document.querySelector(".remote-cursor-label");
    return labelEl ? Number(getComputedStyle(labelEl).opacity) : null;
  });
  ok(activeOpacity !== null && activeOpacity > 0.9, "remote Anon name is fully opaque while the member is typing");
  await owner.page.screenshot({ path: path.join(SHOTS, "01-main-collab.png") });
  await typingPromise;
  await member.page.keyboard.press("Control+Home");
  await owner.page
    .waitForFunction(
      () => {
        const labelEl = document.querySelector(".remote-cursor-label");
        const animations = labelEl?.getAnimations?.() ?? [];
        return animations.some((animation) => animation.effect?.getTiming?.().duration === 300);
      },
      { timeout: 2000 },
    )
    .catch(() => {});
  const cursorAnimation = await owner.page.evaluate(() => {
    const labelEl = document.querySelector(".remote-cursor-label");
    const animations = labelEl?.getAnimations?.() ?? [];
    const move = animations.find((animation) => animation.effect?.getTiming?.().duration === 300);
    return {
      found: !!move,
      duration: move?.effect?.getTiming?.().duration ?? null,
      easing: move?.effect?.getTiming?.().easing ?? "",
    };
  });
  ok(
    cursorAnimation.found && cursorAnimation.duration === 300,
    `remote Anon label glides to its new position with a 300ms FLIP animation (${JSON.stringify(cursorAnimation)})`,
  );

  // The member keeps focus but stops typing: after 5 idle seconds the Anon
  // name tag fades to semi-transparent.
  await sleep(5400);
  const idleCursor = await owner.page.evaluate(() => {
    const cursor = document.querySelector(".remote-cursor");
    const labelEl = cursor?.querySelector(".remote-cursor-label");
    if (!cursor || !labelEl) return null;
    return {
      idle: cursor.classList.contains("is-idle"),
      opacity: Number(getComputedStyle(labelEl).opacity),
    };
  });
  ok(
    idleCursor && idleCursor.idle && idleCursor.opacity > 0.1 && idleCursor.opacity < 0.6,
    `after 5s without input the Anon name becomes semi-transparent (opacity ${idleCursor?.opacity})`,
  );

  // Losing focus hides the remote Anon name completely.
  await member.page.locator(".path-title").click();
  await owner.page.waitForFunction(() => document.querySelectorAll(".remote-cursor-label").length === 0, {
    timeout: 4000,
  });
  ok(true, "remote Anon name hides as soon as that user's editor loses focus");

  // =========================================================================
  step("2. Create /e2e-doc from the New page and test WYSIWYG formatting");
  await owner.page.getByRole("button", { name: "新建" }).click();
  await owner.page.waitForURL("**/new");
  ok((await owner.page.title()).includes("新建文档"), "new page sets document title");
  await owner.page.locator("#new-slug").fill("e2e-doc");
  await owner.page.getByRole("button", { name: /创建并开始书写/ }).click();
  await owner.page.waitForURL("**/e2e-doc");
  await waitShellReady(owner.page);
  await waitEditable(owner.page, true);
  ok((await owner.page.title()) === "/e2e-doc · Coskrib", "article title is set to /e2e-doc · Coskrib");
  ok(
    (await owner.page.locator(".chip-claim").count()) === 0 &&
      (await owner.page.locator(".editor-eyebrow").innerText()).includes("公开"),
    "creator is Owner (claim action gone, footer stays concise without role text)",
  );

  // Header alignment: brand mark and URL title stay vertically centered in
  // one row; the document status eyebrow now lives in the editor footer.
  const headerAlign = await owner.page.evaluate(() => {
    const box = (selector) => document.querySelector(selector)?.getBoundingClientRect();
    const brand = box(".header-brand");
    const title = box(".path-title");
    const eyebrow = box(".editor-eyebrow");
    const footer = box(".editor-footer");
    const save = box(".editor-footer .save-state");
    const meta = box(".editor-footer .editor-meta");
    if (!brand || !title || !eyebrow || !footer || !save || !meta) return null;
    return {
      centerDelta: Math.abs((brand.top + brand.height / 2) - (title.top + title.height / 2)),
      eyebrowInFooter: eyebrow.top >= footer.top - 1 && eyebrow.bottom <= footer.bottom + 1,
      eyebrowBelowTitle: eyebrow.top >= title.bottom,
      eyebrowBetween: eyebrow.left >= save.right - 1 && eyebrow.right <= meta.left + 1,
    };
  });
  ok(
    headerAlign &&
      headerAlign.centerDelta <= 1.5 &&
      headerAlign.eyebrowInFooter &&
      headerAlign.eyebrowBelowTitle &&
      headerAlign.eyebrowBetween,
    `brand/title stay vertically centered (center Δ${headerAlign?.centerDelta.toFixed(1)}px) and the status eyebrow sits centered in the editor footer`,
  );
  const pathDisplay = await owner.page.evaluate(() => ({
    text: document.querySelector(".path-title")?.textContent?.trim() || "",
    hostNodes: document.querySelectorAll(".site-header .path-host, .path-measure").length,
  }));
  ok(
    pathDisplay.text === "/e2e-doc" && pathDisplay.hostNodes === 0,
    `article header shows only /slug without the host or port (${JSON.stringify(pathDisplay)})`,
  );

  await owner.page.locator(".ProseMirror").click();
  await owner.page.keyboard.type("普通 ");
  for (const token of ["**加粗** ", "*斜体* ", "__下划线__ ", "~~删除线~~ ", "||剧透|| ", "`代码` ", "[链接](https://example.com)"]) {
    await owner.page.keyboard.type(token, { delay: 15 });
  }
  await sleep(350);
  let html = await editorHTML(owner.page);
  ok(html.includes("<strong>加粗</strong>"), "Markdown shortcut **text** becomes bold");
  ok(html.includes("<em>斜体</em>"), "Markdown shortcut *text* becomes italic");
  ok(html.includes('<u class="md-underline">下划线</u>'), "Markdown shortcut __text__ becomes underline");
  ok(html.includes('<s class="md-strike">删除线</s>'), "Markdown shortcut ~~text~~ becomes strikethrough");
  ok(html.includes('class="md-spoiler"') && html.includes(">剧透</span>"), "Markdown shortcut ||text|| becomes spoiler");
  ok(html.includes('<code class="md-code-inline">代码</code>'), "backticks become inline code");
  ok(html.includes('href="https://example.com"') && html.includes(">链接</a>"), "Markdown link syntax becomes a link");
  const linkPopupPromise = owner.context.waitForEvent("page", { timeout: 6000 });
  await owner.page.locator(".ProseMirror a.md-link").first().click();
  const linkPopup = await linkPopupPromise;
  await sleep(250);
  ok(linkPopup.url().includes("example.com"), `clicking a link opens it in a new tab (${linkPopup.url()})`);
  await linkPopup.close();
  await owner.page.bringToFront();
  await owner.page.locator(".ProseMirror").focus();
  await owner.page.keyboard.press("Control+End");
  const strikeColor = await owner.page
    .locator(".ProseMirror .md-strike")
    .first()
    .evaluate((el) => getComputedStyle(el).textDecorationColor);
  ok(strikeColor === "rgb(196, 58, 46)", `strikethrough line uses the red accent (${strikeColor})`);

  // Headings + automatic right-hand outline.
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("# 第一章节", { delay: 20 });
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("## 小节 **重点**", { delay: 20 });
  await sleep(300);
  html = await editorHTML(owner.page);
  ok(
    html.includes('id="第一章节"') &&
      html.includes('class="doc-heading doc-h1"') &&
      html.includes(">第一章节</h1>"),
    "typing '# ' turns a paragraph into a level-1 heading with a stable anchor id",
  );
  ok(
    html.includes('id="小节-重点"') &&
      html.includes('class="doc-heading doc-h2"') &&
      html.includes(">小节 <strong>重点</strong></h2>"),
    "typing '## ' creates a level-2 heading with inline marks and anchor id",
  );
  const visibleToolbarLabels = await owner.page
    .locator(".editor-toolbar .tool-btn")
    .evaluateAll((buttons) => buttons.map((button) => button.getAttribute("aria-label")));
  ok(
    JSON.stringify(visibleToolbarLabels) ===
      JSON.stringify(["撤销", "重做", "加粗", "斜体", "下划线", "删除线", "链接", "插入图片"]),
    "toolbar only exposes undo/redo, basic inline marks, link and image",
  );
  ok(
    (await owner.page.locator('button[aria-label="标题 1"], button[aria-label="代码块"], button[aria-label="引用"]').count()) === 0,
    "heading, code, quote and divider markdown controls are hidden from the toolbar",
  );
  await owner.page.waitForSelector(".outline-aside .outline-item", { timeout: 3000 });
  const outlineVisible = await owner.page.locator(".outline-aside").isVisible();
  const outlineItems = await owner.page.locator(".outline-aside .outline-item").allInnerTexts();
  ok(
    outlineVisible &&
      outlineItems.length === 2 &&
      outlineItems[0].includes("第一章节") &&
      outlineItems[1].includes("小节 重点"),
    "right-hand outline appears automatically and lists headings in order",
  );
  await owner.page.locator(".outline-aside .outline-item", { hasText: "第一章节" }).click();
  await sleep(350);
  ok(
    (await owner.page.locator(".outline-aside .outline-item.active").innerText()).includes("第一章节"),
    "clicking an outline entry highlights and navigates to that heading",
  );
  await owner.page.setViewportSize({ width: 1024, height: 860 });
  await sleep(350);
  const midLayout = await owner.page.evaluate(() => {
    const box = (s) => document.querySelector(s)?.getBoundingClientRect();
    const card = box(".editor-sheet");
    const header = box(".site-header");
    const aside = box(".outline-aside");
    return {
      asideVisible: !!aside && aside.width > 100,
      cardLeft: card?.left || 0,
      cardTop: card?.top || 0,
      headerLeft: header?.left || 0,
      headerRight: header?.right || 0,
      asideRight: aside?.right || 0,
      asideTop: aside?.top || 0,
      asideBottom: aside?.bottom || 0,
      chipVisible: !!document.querySelector(".outline-chip") && getComputedStyle(document.querySelector(".outline-chip")).display !== "none",
    };
  });
  ok(
    midLayout.asideVisible &&
      Math.abs(midLayout.headerLeft - midLayout.cardLeft) <= 1 &&
      Math.abs(midLayout.headerRight - midLayout.asideRight) <= 1 &&
      Math.abs(midLayout.asideTop - midLayout.cardTop) <= 1 &&
      !midLayout.chipVisible,
    `mid-size screens show the outline rail below the header, aligned with the editor card; header spans editor + outline (${Math.round(midLayout.cardTop)}px top)`,
  );
  await owner.page.setViewportSize({ width: 900, height: 860 });
  await sleep(350);
  const compactLayout = await owner.page.evaluate(() => {
    const h = document.querySelector(".site-header")?.getBoundingClientRect();
    const c = document.querySelector(".editor-sheet")?.getBoundingClientRect();
    return { headerW: h?.width || 0, cardW: c?.width || 0, leftDelta: Math.abs((h?.left || 0) - (c?.left || 0)) };
  });
  ok(
    !(await owner.page.locator(".outline-aside").isVisible()) &&
      (await owner.page.locator(".outline-chip").isVisible()) &&
      Math.abs(compactLayout.headerW - compactLayout.cardW) <= 1 &&
      compactLayout.leftDelta <= 1,
    "below 960px the outline rail collapses into a header button and the header matches the editor card width",
  );
  await owner.page.locator(".outline-chip").click();
  await owner.page.waitForSelector(".outline-drawer", { timeout: 3000 });
  ok(await owner.page.locator(".outline-drawer").isVisible(), "header outline button opens the outline drawer");
  await owner.page.locator(".outline-drawer-close").click();
  await owner.page.waitForSelector(".outline-drawer", { state: "detached" });
  await owner.page.setViewportSize({ width: 1440, height: 960 });
  await sleep(300);

  // In-document search via Ctrl+F.
  await owner.page.keyboard.press("Control+f");
  await owner.page.waitForSelector(".search-bar", { timeout: 3000 });
  await owner.page.locator(".search-input").fill("第一章节");
  await sleep(150);
  const searchCountText = (await owner.page.locator(".search-count").innerText()).trim();
  ok(searchCountText === "1 / 1" && (await owner.page.locator(".search-match").count()) === 1, `Ctrl+F finds text in the document (${searchCountText})`);
  await owner.page.keyboard.press("Escape");
  await owner.page.waitForSelector(".search-bar", { state: "detached", timeout: 3000 });
  ok((await owner.page.locator(".search-match").count()) === 0, "closing search clears highlights");

  await owner.page.locator(".ProseMirror").click();
  await owner.page.keyboard.press("Control+End");

  // Blockquote, code block, fence exit.
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("> 引用内容", { delay: 20 });
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("```js ", { delay: 25 });
  await owner.page.keyboard.type("const x = 1;", { delay: 10 });
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("```", { delay: 20 });
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("结束", { delay: 15 });
  await sleep(300);
  html = await editorHTML(owner.page);
  ok(html.includes('<blockquote class="md-quote"><p>引用内容</p></blockquote>'), "typing '> ' creates a blockquote");
  ok(
    html.includes('<pre class="md-pre" data-lang="js"><code>const x = 1;</code></pre>'),
    "```js + space creates a language-tagged code block, ``` + Enter exits it",
  );
  ok((await owner.page.locator(".ProseMirror p").last().innerText()) === "结束", "text continues in a normal paragraph after the code block");

  // Horizontal rule via Markdown input, with the caret moving into a fresh paragraph below.
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("----", { delay: 30 });
  await sleep(250);
  html = await editorHTML(owner.page);
  ok(html.includes('<hr class="md-hr"'), "typing ---- converts the line into a horizontal rule");
  await owner.page.keyboard.type("分割线后", { delay: 15 });
  await sleep(200);
  ok((await owner.page.locator(".ProseMirror p").last().innerText()) === "分割线后", "caret lands in the paragraph after the horizontal rule");

  // Toolbar: bold via button, undo and redo.
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("toolbar", { delay: 15 });
  await owner.page.keyboard.press("Shift+Home");
  await owner.page.locator('button[aria-label="加粗"]').click();
  await sleep(250);
  html = await editorHTML(owner.page);
  ok(html.includes("<strong>toolbar</strong>"), "toolbar Bold applies the strong mark");
  ok((await owner.page.locator('button[aria-label="加粗"]').getAttribute("aria-pressed")) === "true", "toolbar reflects active mark state");
  const strongBefore = await owner.page.locator(".ProseMirror strong").count();
  await owner.page.locator('button[aria-label="撤销"]').click();
  await sleep(250);
  const strongUndo = await owner.page.locator(".ProseMirror strong").count();
  ok(strongUndo === strongBefore - 1, "undo reverts only the local formatting action");
  await owner.page.locator('button[aria-label="重做"]').click();
  await sleep(250);
  ok((await owner.page.locator(".ProseMirror strong").count()) === strongBefore, "redo restores the action");

  // Member already on /main cannot see e2e-doc; navigate member there.
  await member.page.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await waitShellReady(member.page);
  await waitEditable(member.page, true);
  await member.page.waitForFunction(() => document.querySelector(".ProseMirror")?.innerHTML.includes("<strong>加粗</strong>"), { timeout: 8000 });
  ok(true, "second client loads the shared ProseMirror document with all formatting");

  // Regression: page reloads must not merge a blank placeholder paragraph into the document.
  const signatureBeforeReloads = await blockSignature(owner.page);
  for (let i = 0; i < 3; i += 1) {
    await owner.page.reload({ waitUntil: "domcontentloaded" });
    await waitShellReady(owner.page);
    await waitEditable(owner.page, true);
    await owner.page.waitForFunction(() => document.querySelector(".ProseMirror")?.innerHTML.includes("<strong>加粗</strong>"), { timeout: 8000 });
  }
  const signatureAfterReloads = await blockSignature(owner.page);
  ok(
    signatureAfterReloads.length === signatureBeforeReloads.length &&
      signatureAfterReloads[0] === signatureBeforeReloads[0] &&
      signatureAfterReloads[0].split(":")[1].trim().length > 0,
    "reloading the editor three times keeps the document blocks unchanged (no blank line added)",
  );

  // Spoiler only reveals on click, and re-covers 5 seconds after the pointer leaves.
  const spoiler = owner.page.locator(".ProseMirror .md-spoiler").first();
  ok((await owner.page.locator(".ProseMirror .md-spoiler-revealed").count()) === 0, "spoiler starts hidden");
  await spoiler.hover();
  await sleep(250);
  ok((await owner.page.locator(".ProseMirror .md-spoiler-revealed").count()) === 0, "hovering a spoiler does not reveal it");
  await spoiler.click();
  await owner.page.waitForSelector(".ProseMirror .md-spoiler-revealed", { timeout: 3000 });
  ok(true, "clicking a spoiler reveals it while editing");
  const spoilerBox = await spoiler.boundingBox();
  await owner.page.mouse.move(10, 10);
  await sleep(5300);
  ok(
    spoilerBox && (await owner.page.locator(".ProseMirror .md-spoiler-revealed").count()) === 0,
    "spoiler covers itself again 5 seconds after the pointer leaves",
  );
  await spoiler.click();
  await owner.page.waitForSelector(".ProseMirror .md-spoiler-revealed", { timeout: 3000 });
  await spoiler.click();
  await owner.page.waitForFunction(() => !document.querySelector(".ProseMirror .md-spoiler-revealed"), { timeout: 3000 });
  ok(true, "clicking the spoiler again hides it immediately");

  // =========================================================================
  step("3. Images: right-click upload, inline thumbnail, lightbox, toolbar upload");
  await owner.page.bringToFront();
  await owner.page.locator(".ProseMirror").click();
  await owner.page.keyboard.press("Control+End");
  const editorBox = await owner.page.locator(".ProseMirror").boundingBox();
  await owner.page.locator(".ProseMirror").click({
    button: "right",
    position: { x: Math.min(editorBox.width - 40, 360), y: editorBox.height - 24 },
  });
  await owner.page.waitForSelector(".ctx-menu", { timeout: 3000 });
  const ctxUploadText = await owner.page.locator(".ctx-item", { hasText: "上传图片" }).innerText();
  ok(
    ctxUploadText.includes("上传图片") && !ctxUploadText.includes("右键"),
    "right-click opens the custom upload menu without the redundant right-click hint",
  );
  const ctxFormatLabels = await owner.page
    .locator(".ctx-format-btn")
    .evaluateAll((buttons) => buttons.map((button) => button.getAttribute("aria-label")));
  ok(
    JSON.stringify(ctxFormatLabels) === JSON.stringify(["加粗", "斜体", "下划线", "删除线"]) &&
      (await owner.page.locator(".ctx-item", { hasText: "插入分割线" }).count()) === 0 &&
      (await owner.page.locator(".ctx-item", { hasText: "复制为 Markdown" }).count()) === 1,
    "right-click menu keeps basic marks and hides markdown block/divider tools",
  );
  await sleep(260);
  await owner.page.screenshot({ path: path.join(SHOTS, "02-context-menu.png") });
  const chooserPromise = owner.page.waitForEvent("filechooser");
  await owner.page.locator(".ctx-item", { hasText: "上传图片" }).click();
  const chooser = await chooserPromise;
  await chooser.setFiles(photoPath);
  await owner.page.waitForSelector(".doc-image img", { timeout: 10000 });
  const imgSrc = await owner.page.locator(".doc-image img").first().getAttribute("src");
  ok(
    /^\/api\/articles\/e2e-doc\/attachments\/[A-Za-z0-9_-]+\?variant=thumb$/.test(imgSrc || ""),
    "uploaded image is inserted as a generated thumbnail variant",
  );
  const originalImgUrl = (imgSrc || "").replace(/\?variant=thumb$/, "");
  await member.page.waitForSelector(".doc-image img", { timeout: 8000 });
  ok((await member.page.locator(".doc-image img").first().getAttribute("src")) === imgSrc, "image thumbnail syncs live to the other client");
  const thumbBox = await owner.page.locator(".doc-image-thumb").first().boundingBox();
  ok(
    thumbBox &&
      Math.abs(thumbBox.width - 32) <= 2 &&
      Math.abs(thumbBox.height - 32) <= 2,
    `thumbnails use one consistent 32px square ratio (${Math.round(thumbBox?.width || 0)}×${Math.round(thumbBox?.height || 0)})`,
  );
  await owner.page.waitForFunction(() => document.querySelector(".editor-footer")?.innerText.includes("已自动保存"), { timeout: 5000 });
  await sleep(200);
  await owner.page.screenshot({ path: path.join(SHOTS, "03-editor-with-image.png") });

  // Toolbar image button inserts a second image at the end.
  await owner.page.locator(".ProseMirror").click();
  await owner.page.keyboard.press("Control+End");
  const chooser2Promise = owner.page.waitForEvent("filechooser");
  await owner.page.locator('button[aria-label="插入图片"]').click();
  const chooser2 = await chooser2Promise;
  await chooser2.setFiles(photoPath);
  await owner.page.waitForFunction(() => document.querySelectorAll(".doc-image").length >= 2, { timeout: 10000 });
  await member.page.waitForFunction(() => document.querySelectorAll(".doc-image").length >= 2, { timeout: 8000 });
  ok(true, "toolbar image button uploads and inserts another image (synced)");

  // Lightbox.
  await member.page.bringToFront();
  await member.page.locator(".doc-image").first().click();
  await member.page.waitForSelector(".lightbox-img", { timeout: 4000 });
  await member.page.waitForFunction(() => {
    const img = document.querySelector(".lightbox-img");
    return img && img.complete && img.naturalWidth > 0;
  });
  ok(
    (await member.page.locator(".lightbox-img").getAttribute("src")) === `${originalImgUrl}?variant=preview`,
    "lightbox loads the compressed preview variant instead of the original",
  );
  const lightboxStage = await member.page.locator(".lightbox-stage").boundingBox();
  const imgBeforeZoom = await member.page.locator(".lightbox-img").evaluate((el) => el.style.transform);
  await member.page.mouse.move(lightboxStage.x + lightboxStage.width / 2, lightboxStage.y + lightboxStage.height / 2);
  await member.page.mouse.wheel(0, -350);
  await sleep(250);
  const zoomState = await member.page.locator(".lightbox-img").evaluate((el) => ({
    transform: el.style.transform,
    resetButton: !!document.querySelector('.lightbox-actions button[title="复位缩放"]'),
  }));
  ok(
    imgBeforeZoom.includes("scale(1)") && !zoomState.transform.includes("scale(1)") && zoomState.resetButton,
    "mouse wheel zooms the lightbox image and reveals the reset control",
  );
  const zoomedBox = await member.page.locator(".lightbox-img").boundingBox();
  await member.page.mouse.move(zoomedBox.x + zoomedBox.width / 2, zoomedBox.y + zoomedBox.height / 2);
  await member.page.mouse.down();
  await member.page.mouse.move(zoomedBox.x + zoomedBox.width / 2 + 40, zoomedBox.y + zoomedBox.height / 2 + 25, { steps: 4 });
  await member.page.mouse.up();
  await sleep(200);
  const draggedTransform = await member.page.locator(".lightbox-img").evaluate((el) => el.style.transform);
  ok(draggedTransform !== zoomState.transform, "dragging pans the zoomed lightbox image");
  await member.page.locator('.lightbox-actions button[title="复位缩放"]').click();
  await sleep(200);
  const resetState = await member.page.locator(".lightbox-img").evaluate((el) => el.style.transform);
  ok(resetState.includes("scale(1)"), "reset control restores the lightbox image to fit");
  await member.page.mouse.wheel(0, -300);
  await sleep(200);
  await member.page.screenshot({ path: path.join(SHOTS, "04-lightbox.png") });
  await member.page.keyboard.press("Escape");
  await member.page.waitForSelector(".lightbox-img", { state: "detached", timeout: 4000 });
  ok(true, "Escape closes the lightbox");

  // =========================================================================
  step("4. Downloads (.md / .txt) and Rust-rendered SEO shell");
  await sleep(1100);
  await owner.page.bringToFront();
  const footerVersion = (await owner.page.locator(".editor-footer .editor-eyebrow .app-version").innerText()).trim();
  ok(footerVersion === "v0.0.2", "version is shown inside the editor footer (v0.0.2)");
  const footerGroupInfo = await owner.page.evaluate(() => {
    const footer = document.querySelector(".editor-footer")?.getBoundingClientRect();
    const eyebrow = document.querySelector(".editor-footer .editor-eyebrow")?.getBoundingClientRect();
    const save = document.querySelector(".editor-footer .save-state")?.getBoundingClientRect();
    const meta = document.querySelector(".editor-footer .editor-meta")?.getBoundingClientRect();
    const privacy = document.querySelector(".editor-eyebrow .workspace-foot-link");
    if (!footer || !eyebrow || !save || !meta || !privacy) return null;
    return {
      centeredDelta: Math.abs((eyebrow.left + eyebrow.right) / 2 - (footer.left + footer.right) / 2),
      eyebrowText: document.querySelector(".editor-eyebrow")?.innerText || "",
      metaText: document.querySelector(".editor-meta")?.innerText || "",
      privacyHref: privacy.getAttribute("href"),
      privacyInGroup: !!privacy.closest(".editor-eyebrow"),
      belowCardRemoved: !document.querySelector(".workspace-foot"),
      metaTop: meta.top,
      eyebrowTop: eyebrow.top,
    };
  });
  ok(
    footerGroupInfo &&
      footerGroupInfo.centeredDelta <= 2 &&
      footerGroupInfo.eyebrowText.includes("COSKRIB") &&
      footerGroupInfo.eyebrowText.includes("隐私说明") &&
      footerGroupInfo.eyebrowText.includes("v0.0.2") &&
      !footerGroupInfo.eyebrowText.includes("共享文档") &&
      !footerGroupInfo.eyebrowText.includes("OWNER") &&
      !footerGroupInfo.metaText.includes("右键上传图片") &&
      footerGroupInfo.metaText.includes("字符") &&
      footerGroupInfo.privacyHref === "/privacy" &&
      footerGroupInfo.privacyInGroup &&
      footerGroupInfo.belowCardRemoved,
    "footer keeps only COSKRIB · visibility · privacy · version centered and drops role/upload hint",
  );

  // Privacy page is available both through the SPA and as server-rendered HTML.
  const privacyRaw = await fetch(`${BASE}/privacy`);
  const privacyHtml = await privacyRaw.text();
  ok(
    privacyRaw.status === 200 &&
      privacyHtml.includes("隐私说明") &&
      privacyHtml.includes("我们处理哪些数据") &&
      privacyHtml.includes("v0.0.2"),
    "/privacy returns a server-rendered privacy notice with the version",
  );
  const privacyPage = await owner.context.newPage();
  await privacyPage.goto(`${BASE}/privacy`, { waitUntil: "domcontentloaded" });
  await privacyPage.waitForSelector(".privacy-copy");
  ok(
    (await privacyPage.title()) === "隐私说明 · Coskrib" &&
      (await privacyPage.locator(".privacy-copy").innerText()).includes("第三方") &&
      (await privacyPage.locator('.privacy-foot a[href="/main"]').count()) === 1,
    "SPA privacy page renders the notice and a link back to /main",
  );
  await privacyPage.close();

  const mdDownloadPromise = owner.page.waitForEvent("download");
  await chooseDownload(owner.page, /下载 Markdown/);
  const mdDownload = await mdDownloadPromise;
  ok(mdDownload.suggestedFilename() === "e2e-doc.md", "Markdown download filename is e2e-doc.md");
  const mdPath = await mdDownload.path();
  const mdContent = fs.readFileSync(mdPath, "utf8");
  ok(mdContent.includes("**加粗**") && mdContent.includes("__下划线__") && mdContent.includes("~~删除线~~"), "Markdown export keeps formatting syntax");
  ok(mdContent.includes("||剧透||") && mdContent.includes("> 引用内容") && mdContent.includes("```js\nconst x = 1;\n```"), "Markdown export keeps spoiler, quote and fenced code block");
  ok(mdContent.includes("\n\n----\n\n"), "Markdown export keeps horizontal rules");
  ok(mdContent.includes("# 第一章节") && mdContent.includes("## 小节 **重点**"), "Markdown export keeps heading levels and inline marks");
  ok(mdContent.includes(`![`) && mdContent.includes(originalImgUrl), "Markdown export embeds uploaded images");
  ok(mdContent.startsWith("# /e2e-doc\n") && mdContent.includes("共享文档 · 导出于"), "Markdown export has document header");

  const txtDownloadPromise = owner.page.waitForEvent("download");
  await chooseDownload(owner.page, /下载纯文本/);
  const txtDownload = await txtDownloadPromise;
  ok(txtDownload.suggestedFilename() === "e2e-doc.txt", "plain text download filename is e2e-doc.txt");
  const txtContent = fs.readFileSync(await txtDownload.path(), "utf8");
  ok(txtContent.includes("普通 加粗 斜体 下划线 删除线 剧透 代码 链接"), "plain text export strips formatting syntax");
  ok(txtContent.includes("第一章节") && txtContent.includes("小节 重点"), "plain text export includes heading text");
  ok(txtContent.includes("[图片：") && !txtContent.includes("**加粗**"), "plain text export marks images without Markdown syntax");
  const exportPages = await owner.page.evaluate(async () => {
    const zh = await (await fetch("/api/articles/e2e-doc/export?format=pdf&lang=zh")).text();
    const en = await (await fetch("/api/articles/e2e-doc/export?format=pdf&lang=en")).text();
    const mdEn = await (await fetch("/api/articles/e2e-doc/export?format=md&lang=en")).text();
    return { zh, en, mdEn };
  });
  ok(
    exportPages.zh.includes("打印 / 另存为 PDF") &&
      exportPages.zh.includes("data-print-page") &&
      exportPages.zh.includes("/print-export.js") &&
      exportPages.zh.includes('lang="zh-CN"') &&
      exportPages.en.includes('lang="en"') &&
      exportPages.en.includes("Print / Save as PDF") &&
      exportPages.en.includes("Shared document") &&
      exportPages.mdEn.includes("Shared document · Exported at"),
    "export pages/text follow the selected language and the PDF view exposes a print button",
  );

  // Public page without cookies.
  const seoResponse = await fetch(`${BASE}/e2e-doc`);
  ok(seoResponse.status === 200, "public article page returns 200 without cookies");
  ok(!seoResponse.headers.get("x-robots-tag"), "public page has no noindex header");
  const seoHtml = await seoResponse.text();
  ok(seoHtml.includes("<title>/e2e-doc · Coskrib</title>"), "SEO shell sets per-article title");
  ok(seoHtml.includes('rel="canonical"') && seoHtml.includes('property="og:title"') && seoHtml.includes('name="twitter:card"'), "SEO shell has canonical, Open Graph and Twitter tags");
  ok(seoHtml.includes("application/ld+json") && seoHtml.includes('"@type":"WebPage"'), "SEO shell has JSON-LD");
  ok(
    seoHtml.includes('<h2 id="第一章节" class="md-h md-h1">') &&
      seoHtml.includes('<h3 id="小节-重点" class="md-h md-h2">') &&
      seoHtml.includes('class="md-anchor"') &&
      seoHtml.includes('id="小节-重点"'),
    "SEO shell renders headings as semantic h2/h3 with stable anchor ids and copyable anchors",
  );
  ok(seoHtml.includes("/api/articles/e2e-doc/og.svg") || seoHtml.includes("?variant=preview"), "SEO shell references a share cover image");
  ok(seoHtml.includes("<strong>加粗</strong>") && seoHtml.includes('<blockquote class="md-quote">引用内容</blockquote>'), "SEO shell pre-renders rich document content");
  ok(seoHtml.includes('<pre class="md-pre" data-lang="js"><code class="language-js">const x = 1;</code></pre>'), "SEO shell renders code blocks with language");
  ok(seoHtml.includes('<hr class="md-hr" />'), "SEO shell renders horizontal rules");
  ok(
    seoHtml.includes(`<img class="md-img" src="${originalImgUrl}?variant=thumb"`) &&
      seoHtml.includes(`data-preview="${originalImgUrl}?variant=preview"`),
    "SEO shell renders attachment thumbnails with preview metadata",
  );
  ok(seoHtml.includes("v0.0.2") && seoHtml.includes('href="/privacy"'), "SEO shell footer shows the version and privacy link");
  const health = await (await fetch(`${BASE}/api/health`)).json();
  ok(health.status === "ok" && health.version === "0.0.2", "health endpoint reports the matching app version");
  ok(!seoHtml.includes("undefined") || !seoHtml.includes(">undefined<"), "SEO shell contains no placeholder garbage");

  const mediaRes = await fetch(`${BASE}${originalImgUrl}`);
  const thumbRes = await fetch(`${BASE}${imgSrc}`);
  const previewRes = await fetch(`${BASE}${originalImgUrl}?variant=preview`);
  const hotlinkRes = await fetch(`${BASE}${originalImgUrl}`, { headers: { "Sec-Fetch-Site": "cross-site" } });
  ok(
    mediaRes.status === 200 &&
      mediaRes.headers.get("content-type") === "image/png" &&
      thumbRes.headers.get("content-type") === "image/webp" &&
      previewRes.status === 200 &&
      previewRes.headers.get("content-type") === "image/webp" &&
      hotlinkRes.status === 403,
    "public image variants are crawlable while third-party hotlinking is blocked",
  );
  const sitemap = await (await fetch(`${BASE}/sitemap.xml`)).text();
  ok(sitemap.includes("/e2e-doc</loc>") && sitemap.includes("/main</loc>"), "sitemap lists public indexable articles");
  const robots = await (await fetch(`${BASE}/robots.txt`)).text();
  ok(robots.includes("Disallow: /api/") && robots.includes("Sitemap:") && robots.includes("/sitemap.xml"), "robots.txt points to sitemap and hides API");
  const notFound = await fetch(`${BASE}/no-such-sheet`);
  ok(notFound.status === 404 && notFound.headers.get("x-robots-tag") === "noindex, nofollow" && (await notFound.text()).includes("这张纸不存在"), "missing slug returns real 404 + noindex");
  const newPageRes = await fetch(`${BASE}/new`);
  ok(newPageRes.headers.get("x-robots-tag") === "noindex, nofollow", "/new is noindex");
  const favicon = await fetch(`${BASE}/favicon.ico`, { redirect: "manual" });
  ok([301, 302, 307, 308].includes(favicon.status), "favicon.ico redirects to the SVG icon");

  // No-JS SEO view.
  const noJs = await browser.newContext({ javaScriptEnabled: false, viewport: { width: 1280, height: 900 } });
  const noJsPage = await noJs.newPage();
  await noJsPage.goto(`${BASE}/e2e-doc`);
  const staticText = await noJsPage.locator("body").innerText();
  ok(
    staticText.includes("加粗") && staticText.includes("第一章节") && staticText.includes("引用内容") && staticText.includes("结束"),
    "no-JS crawler view exposes real document content including headings",
  );
  await noJsPage.screenshot({ path: path.join(SHOTS, "05-seo-static.png") });
  await noJs.close();

  // New article page visual.
  const newPageTab = await owner.context.newPage();
  await newPageTab.goto(`${BASE}/new`);
  await newPageTab.waitForSelector(".new-card");
  await sleep(650);
  await newPageTab.screenshot({ path: path.join(SHOTS, "06-new-page.png") });
  await newPageTab.close();

  // =========================================================================
  step("5. Lock: existing members keep editing, newcomers become read-only, unlock upgrades them");
  const newcomer = await newSession("newcomer", { width: 1440, height: 960 }, { screen: { width: 1600, height: 900 } });
  await newcomer.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(newcomer.page);
  await waitEditable(newcomer.page, true);

  await owner.page.bringToFront();
  await openMore(owner.page);
  await chooseMenu(owner.page, /锁定编辑/);
  await owner.page.waitForFunction(() => document.querySelector(".editor-eyebrow")?.textContent.includes("已锁定"), { timeout: 6000 });
  ok((await owner.page.locator(".editor-eyebrow").innerText()).includes("已锁定"), "owner locks the article from the More menu");
  await sleep(300);
  await member.page.bringToFront();
  await waitEditable(member.page, true);
  await member.page.locator(".ProseMirror").click();
  await member.page.keyboard.press("Control+End");
  await member.page.keyboard.type(" 锁定后成员继续写", { delay: 15 });
  await owner.page.waitForFunction(() => (document.querySelector(".ProseMirror")?.innerText || "").includes("锁定后成员继续写"), { timeout: 8000 });
  ok(true, "existing member can still edit while locked");

  await newcomer.page.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await newcomer.page.waitForSelector(".ProseMirror", { timeout: 10000 });
  await newcomer.page.waitForSelector(".mode-banner.readonly", { timeout: 8000 });
  await waitEditable(newcomer.page, false);
  ok((await newcomer.page.locator(".mode-banner.readonly").innerText()).includes("只读访客"), "newcomer sees the read-only notice");
  ok((await newcomer.page.locator('button[aria-label="加粗"]').isDisabled()), "toolbar is disabled for read-only visitors");
  const beforeAttempt = await editorText(newcomer.page);
  await newcomer.page.locator(".ProseMirror").click();
  await newcomer.page.keyboard.type("不应该出现", { delay: 15 });
  await sleep(400);
  ok((await editorText(newcomer.page)) === beforeAttempt, "editing is blocked for read-only visitors");
  await sleep(450);
  await newcomer.page.screenshot({ path: path.join(SHOTS, "07-locked-readonly.png") });

  await owner.page.bringToFront();
  await openMore(owner.page);
  await chooseMenu(owner.page, /解除锁定/);
  await owner.page.waitForFunction(() => !document.querySelector(".editor-eyebrow")?.textContent.includes("已锁定"), { timeout: 6000 });
  ok(true, "owner unlocks the article from the More menu");
  await newcomer.page.waitForFunction(
    () => !document.querySelector(".mode-banner.readonly") && document.querySelector(".ProseMirror")?.getAttribute("contenteditable") === "true",
    { timeout: 12000 },
  );
  ok(true, "unlock automatically upgrades the connected guest to an editable member");
  await newcomer.page.bringToFront();
  await newcomer.page.locator(".ProseMirror").click();
  await newcomer.page.keyboard.press("Control+End");
  await newcomer.page.keyboard.type(" 解锁后新访客加入", { delay: 15 });
  await owner.page.waitForFunction(() => (document.querySelector(".ProseMirror")?.innerText || "").includes("解锁后新访客加入"), { timeout: 8000 });
  ok(true, "upgraded newcomer can edit and the owner sees it live");

  // =========================================================================
  step("6. Settings: indexing opt-out, private PIN, wrong PIN, PIN rotation, back to public");
  await owner.page.bringToFront();
  await owner.page.waitForFunction(() => document.querySelectorAll(".toast").length === 0, { timeout: 8000 });
  // Shorter viewport forces the dialog to scroll so the custom scrollbar and
  // rounded corners can be visually verified in the screenshot.
  await owner.page.setViewportSize({ width: 1440, height: 700 });
  await openSettings(owner.page);
  const settings = owner.page.locator(".modal-card");
  await settings.waitFor({ state: "visible" });
  ok((await settings.locator(".modal-title").innerText()) === "文章设置", "settings dialog opens from the More menu");
  const dialogScroll = await settings.evaluate((el) => {
    const scroll = el.querySelector(".modal-scroll");
    return {
      scrollable: !!scroll && scroll.scrollHeight > scroll.clientHeight + 20,
      radius: Number.parseFloat(getComputedStyle(el).borderRadius),
      overflow: getComputedStyle(el).overflow,
    };
  });
  ok(
    dialogScroll.scrollable && dialogScroll.radius >= 20 && dialogScroll.overflow === "hidden",
    "settings dialog scrolls inside its rounded card without an OS scrollbar gutter",
  );
  await sleep(450);
  await owner.page.screenshot({ path: path.join(SHOTS, "08-settings.png") });

  const indexSwitch = settings.getByRole("switch", { name: "允许搜索引擎收录" });
  ok((await indexSwitch.getAttribute("aria-checked")) === "true", "indexing switch starts on for public articles");
  await indexSwitch.click();
  await owner.page.waitForFunction(() => {
    const sw = document.querySelector('[role="switch"][aria-label="允许搜索引擎收录"]');
    return sw?.getAttribute("aria-checked") === "false";
  }, { timeout: 5000 });
  await sleep(250);
  const noIndexRes = await fetch(`${BASE}/e2e-doc`);
  ok(noIndexRes.headers.get("x-robots-tag") === "noindex, nofollow" && (await noIndexRes.text()).includes('name="robots" content="noindex, nofollow"'), "turning indexing off adds noindex header + meta");
  const sitemapNoIndex = await (await fetch(`${BASE}/sitemap.xml`)).text();
  ok(!sitemapNoIndex.includes("e2e-doc"), "opted-out article disappears from sitemap");
  await indexSwitch.click();
  await owner.page.waitForFunction(() => document.querySelector('[role="switch"][aria-label="允许搜索引擎收录"]')?.getAttribute("aria-checked") === "true", { timeout: 5000 });
  await sleep(250);
  ok((await (await fetch(`${BASE}/sitemap.xml`)).text()).includes("e2e-doc</loc>"), "re-enabling indexing restores sitemap + indexability");

  // Make private.
  await settings.locator(".choice-card", { hasText: "私密" }).click();
  await settings.locator("#settings-pin").fill("2468");
  await settings.getByRole("button", { name: "设为私密" }).click();
  await owner.page.waitForFunction(() => document.querySelector(".editor-eyebrow")?.textContent.includes("私密"), { timeout: 8000 });
  ok(true, "owner switches the article to private with a 4-digit PIN");
  await settings.getByRole("button", { name: "关闭设置" }).click();
  await settings.waitFor({ state: "detached" });

  await member.page.waitForSelector(".gate-card", { timeout: 8000 });
  ok((await member.page.locator(".gate-card").innerText()).includes("私密文档"), "non-owner realtime clients are sent to the PIN gate immediately");
  await member.page.waitForFunction(() => !document.querySelector(".chip-live"), { timeout: 5000 });
  ok(true, "revoked clients no longer keep a live document connection");
  await sleep(550);
  await member.page.screenshot({ path: path.join(SHOTS, "09-pin-gate.png") });

  const privateRes = await fetch(`${BASE}/e2e-doc`);
  const privateHtml = await privateRes.text();
  ok(privateRes.headers.get("x-robots-tag") === "noindex, nofollow", "private page sends noindex header");
  ok(!privateHtml.includes("加粗") && !privateHtml.includes("引用内容") && privateHtml.includes("私密文档"), "private page does not leak document content or OG tags");
  ok(!(await (await fetch(`${BASE}/sitemap.xml`)).text()).includes("e2e-doc"), "private article is removed from sitemap");
  ok((await fetch(`${BASE}${imgSrc}`)).status === 401, "private attachments require authenticated access");

  // Wrong PIN then correct PIN.
  await member.page.bringToFront();
  await member.page.locator("#gate-pin").fill("0000");
  await member.page.getByRole("button", { name: /进入文档/ }).click();
  await member.page.waitForFunction(() => document.querySelector("#gate-error")?.textContent.includes("密码不对"), { timeout: 5000 });
  ok(true, "wrong PIN shows an inline error");
  await member.page.locator("#gate-pin").fill("2468");
  await member.page.getByRole("button", { name: /进入文档/ }).click();
  await waitShellReady(member.page);
  await waitEditable(member.page, true);
  await waitText(member.page, "加粗");
  ok(true, "correct PIN enters the private document with content and edit access");
  await member.page.locator(".ProseMirror").click();
  await member.page.keyboard.press("Control+End");
  await member.page.keyboard.type(" 私密重进成功", { delay: 15 });
  await owner.page.waitForFunction(() => (document.querySelector(".ProseMirror")?.innerText || "").includes("私密重进成功"), { timeout: 8000 });
  ok(true, "member who re-entered with the PIN edits live again");

  // Rotate PIN.
  await owner.page.bringToFront();
  await openSettings(owner.page);
  await settings.waitFor({ state: "visible" });
  await settings.locator("#settings-pin").fill("1357");
  await settings.getByRole("button", { name: "更新密码" }).click();
  await member.page.waitForSelector(".gate-card", { timeout: 8000 });
  ok(true, "rotating the PIN revokes existing non-owner sessions");
  await member.page.locator("#gate-pin").fill("2468");
  await member.page.getByRole("button", { name: /进入文档/ }).click();
  await member.page.waitForFunction(() => document.querySelector("#gate-error")?.textContent.includes("密码不对"), { timeout: 5000 });
  await member.page.locator("#gate-pin").fill("1357");
  await member.page.getByRole("button", { name: /进入文档/ }).click();
  await waitShellReady(member.page);
  await waitEditable(member.page, true);
  ok(true, "new PIN works and the old PIN fails");

  // Back to public.
  await owner.page.bringToFront();
  await settings.locator(".choice-card", { hasText: "公开" }).click();
  await settings.getByRole("button", { name: "转为公开" }).click();
  await owner.page.waitForFunction(() => {
    const text = document.querySelector(".editor-eyebrow")?.textContent || "";
    return text.includes("公开") && !text.includes("私密");
  }, { timeout: 8000 });
  ok(true, "owner can switch the article back to public");
  await settings.getByRole("button", { name: "关闭设置" }).click();
  await settings.waitFor({ state: "detached" });
  await owner.page.setViewportSize({ width: 1440, height: 960 });
  const publicAgain = await fetch(`${BASE}/e2e-doc`);
  ok(publicAgain.status === 200 && !publicAgain.headers.get("x-robots-tag"), "public page is indexable again");

  // =========================================================================
  step("6b. M3 UI: comments, history snapshots, share links and /me page");
  await owner.page.bringToFront();
  await owner.page.locator('button[aria-label="更多操作"]').click();
  await owner.page.getByRole("menuitem", { name: "历史版本" }).click();
  const historyModal = owner.page.locator(".history-modal");
  await historyModal.waitFor({ state: "visible" });
  await historyModal.locator(".history-snapshot-form button").click();
  await historyModal.locator(".history-item").first().waitFor({ state: "visible", timeout: 8000 });
  ok((await historyModal.locator(".history-item").count()) >= 1, "owner can save and list manual history snapshots");
  await historyModal.locator('button[aria-label="关闭历史版本"]').click();
  await historyModal.waitFor({ state: "detached" });

  ok((await owner.page.locator(".chip-comments").innerText()).trim() === "评论", "comment count is hidden until the panel is opened");
  await owner.page.locator(".chip-comments").click();
  const commentsPanel = owner.page.locator(".comments-panel");
  await commentsPanel.waitFor({ state: "visible" });
  await owner.page.waitForFunction(() => /评论 · \d+/.test(document.querySelector(".chip-comments")?.textContent || ""), { timeout: 4000 }).catch(() => {});
  await commentsPanel.locator(".comments-input").fill("E2E 评论：协作顺利");
  await commentsPanel.getByRole("button", { name: /发表评论/ }).click();
  await owner.page.waitForFunction(() => document.querySelector(".comments-list")?.textContent.includes("E2E 评论：协作顺利"), { timeout: 6000 });
  const commentCard = await owner.page.evaluate(() => {
    const item = document.querySelector(".comment-item");
    const avatar = item?.querySelector(".comment-avatar");
    const del = item?.querySelector(".comment-delete");
    if (!item || !avatar || !del) return null;
    const ir = item.getBoundingClientRect();
    const dr = del.getBoundingClientRect();
    const ar = avatar.getBoundingClientRect();
    return {
      avatarText: avatar.textContent.trim(),
      avatarRadius: getComputedStyle(avatar).borderRadius,
      deleteText: del.getAttribute("aria-label"),
      deleteAtTopRight: dr.top - ir.top < 24 && ir.right - dr.right < 20,
      removeButtons: Array.from(item.querySelectorAll("button:not(.comment-delete)")).map((b) => b.textContent.trim()),
      hasResolvedTag: !!item.querySelector(".comment-tag"),
      avatarRound: Math.abs(ar.width - ar.height) <= 1,
      activeLabel: document.querySelector(".chip-comments")?.textContent.trim() || "",
    };
  });
  ok(
    commentCard &&
      /^\d{2}$/.test(commentCard.avatarText) &&
      commentCard.avatarRadius === "50%" &&
      commentCard.avatarRound &&
      commentCard.deleteText === "删除评论" &&
      commentCard.deleteAtTopRight &&
      commentCard.removeButtons.length === 0 &&
      !commentCard.hasResolvedTag &&
      /评论 · \d+/.test(commentCard.activeLabel),
    `comment cards are simplified: NN circle avatar, delete at top-right, no resolve UI, count visible while open (${JSON.stringify(commentCard)})`,
  );
  await commentsPanel.locator('button[aria-label="关闭评论"]').click();
  await commentsPanel.waitFor({ state: "detached" });
  ok((await owner.page.locator(".chip-comments").innerText()).trim() === "评论", "comment count hides again after closing the panel");

  await openSettings(owner.page);
  const m3Settings = owner.page.locator(".modal-card");
  await m3Settings.waitFor({ state: "visible" });
  await m3Settings.getByRole("button", { name: /创建只读分享链接/ }).click();
  await m3Settings.locator(".share-new-row").waitFor({ state: "visible", timeout: 6000 });
  ok((await m3Settings.locator(".share-new-row").innerText()).includes("?share="), "settings creates a read-only share link");
  ok((await m3Settings.locator(".owner-stats-grid").innerText()).length > 0, "settings shows visit statistics for the owner");
  await m3Settings.getByRole("button", { name: /生成配对链接/ }).click();
  await m3Settings.locator(".pair-qr img").waitFor({ state: "visible", timeout: 8000 });
  const pairQrOk = await m3Settings.locator(".pair-qr img").evaluate((img) => img.naturalWidth >= 200 && img.src.startsWith("data:image/png"));
  ok(pairQrOk, "settings renders an Owner pairing QR code for Android scanning");
  const modalScrollInfo = await owner.page.evaluate(() => {
    const card = document.querySelector(".modal-card");
    const scroll = document.querySelector(".modal-card .modal-scroll");
    return {
      cardOverflow: card ? getComputedStyle(card).overflow : "",
      scrollOverflow: scroll ? getComputedStyle(scroll).overflowY : "",
      cardPad: card ? getComputedStyle(card).padding : "",
    };
  });
  ok(
    modalScrollInfo.cardOverflow === "hidden" &&
      modalScrollInfo.scrollOverflow === "auto" &&
      modalScrollInfo.cardPad === "0px",
    `modal scrolls inside an inner clipped layer so scrollbar ends never poke outside corners (${JSON.stringify(modalScrollInfo)})`,
  );
  await m3Settings.locator('button[aria-label="关闭设置"]').click();
  await m3Settings.waitFor({ state: "detached" });

  // Owner member management dialog: search, remove confirmation, ban list and unban.
  const tempMemberCtx = await browser.newContext({
    viewport: { width: 1440, height: 960 },
    screen: { width: 1280, height: 640 },
    locale: "zh-CN",
  });
  const tempMemberPage = await tempMemberCtx.newPage();
  await tempMemberPage.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await waitShellReady(tempMemberPage);
  await waitEditable(tempMemberPage, true);
  await sleep(400);
  const tempProfile = await tempMemberPage.evaluate(async () => (await fetch("/api/me/profile")).json());
  const tempAnonName = tempProfile?.anonName || "";
  await owner.page.bringToFront();
  await openMore(owner.page);
  await chooseMenu(owner.page, /成员管理/);
  const membersModal = owner.page.locator(".members-modal");
  await membersModal.waitFor({ state: "visible" });
  await membersModal.locator(".members-row").first().waitFor({ state: "visible", timeout: 6000 });
  const memberTabs = await membersModal.locator(".members-tab").allInnerTexts();
  const memberRows = await membersModal.locator(".members-row").allInnerTexts();
  ok(
    (await membersModal.locator(".modal-title").innerText()) === "成员管理" &&
      memberTabs.some((tab) => tab.includes("成员")) &&
      memberTabs.some((tab) => tab.includes("编辑申请")) &&
      memberTabs.some((tab) => tab.includes("已移除")) &&
      memberRows.some((row) => row.includes("Owner")) &&
      memberRows.length >= 2,
    `owner has a dedicated 成员管理 dialog with members, requests and removed tabs (${JSON.stringify({ memberTabs, rows: memberRows.length })})`,
  );
  const memberSearch = membersModal.locator(".members-search input");
  await memberSearch.fill("no-such-member-xyz");
  await membersModal.getByText("没有匹配的成员。").waitFor({ state: "visible" });
  await memberSearch.fill("");
  await sleep(150);
  const removableRow = membersModal.locator(".members-row", { hasText: tempAnonName }).first();
  await removableRow.getByRole("button", { name: /移除/ }).click();
  await removableRow.locator(".member-confirm").waitFor({ state: "visible" });
  ok(true, "removing a member asks for confirmation first");
  await removableRow.getByRole("button", { name: "确认移除" }).click();
  await owner.page.waitForFunction(() => Array.from(document.querySelectorAll(".toast")).some((el) => el.textContent.includes("已移除成员")), { timeout: 5000 });
  await sleep(300);
  await membersModal.locator(".members-tab", { hasText: "已移除" }).click();
  await membersModal.locator(".members-row").first().waitFor({ state: "visible", timeout: 5000 });
  const bannedRowText = await membersModal.locator(".members-row").first().innerText();
  ok(bannedRowText.includes("移除于"), `removed member appears in the ban list (${bannedRowText.replace(/\n/g, " | ").slice(0, 80)})`);
  await membersModal.locator(".members-row").first().getByRole("button", { name: "解除封禁" }).click();
  await owner.page.waitForFunction(() => Array.from(document.querySelectorAll(".toast")).some((el) => el.textContent.includes("已解除封禁")), { timeout: 5000 });
  await membersModal.getByText("没有被移除或封禁的用户。").waitFor({ state: "visible", timeout: 5000 });
  ok(true, "owner can lift a ban from the removed list");
  await membersModal.locator('button[aria-label="关闭成员管理"]').click();
  await membersModal.waitFor({ state: "detached" });
  await tempMemberCtx.close();

  await owner.page.bringToFront();
  await openMore(owner.page);
  await chooseMenu(owner.page, /个人设置/);
  await owner.page.waitForURL("**/me");
  await owner.page.waitForSelector(".me-page", { timeout: 8000 });
  ok(
    (await owner.page.locator(".me-back-btn").innerText()).includes("返回上一页") &&
      (await owner.page.locator(".bare-lang-btn").count()) === 1,
    "/me exposes a smart back button and a header language toggle",
  );
  await owner.page.locator(".me-back-btn").click();
  await owner.page.waitForURL("**/e2e-doc", { timeout: 6000 });
  await waitShellReady(owner.page);
  ok(true, "/me back button returns to the previous in-app article instead of /main");

  await owner.page.goto(`${BASE}/me`, { waitUntil: "domcontentloaded" });
  await owner.page.waitForSelector(".me-page", { timeout: 8000 });
  await owner.page.waitForFunction(() => document.querySelector(".me-list")?.textContent.includes("/e2e-doc"), { timeout: 8000 });
  ok(
    (await owner.page.locator(".me-page").innerText()).includes("个人设置") &&
      (await owner.page.title()) === "个人设置 · Coskrib",
    "/me page is titled 个人设置 and lists created and joined articles",
  );
  const meAvatarInfo = await owner.page.locator(".me-avatar").evaluate((el) => ({
    text: el.textContent.trim(),
    radius: getComputedStyle(el).borderRadius,
  }));
  ok(
    /^\d{2}$/.test(meAvatarInfo.text) && meAvatarInfo.radius === "50%",
    `profile avatar uses the two-digit anon number in a circle (${meAvatarInfo.text})`,
  );
  const meContentOnTop = await owner.page.evaluate(() => {
    const card = document.querySelector(".me-page .me-card");
    if (!card) return false;
    const rect = card.getBoundingClientRect();
    const top = document.elementFromPoint(rect.left + rect.width / 2, rect.top + 24);
    return !!top && !!top.closest(".me-page");
  });
  ok(meContentOnTop, "/me content is visibly painted above the ambient background");
  await owner.page.locator(".me-item", { hasText: "/e2e-doc" }).locator('button[aria-label="收藏"]').click();
  await owner.page.waitForFunction(() => document.querySelector(".me-item")?.textContent.length > 0, { timeout: 4000 });
  await owner.page.locator(".me-search input").fill("e2e-doc");
  await owner.page.locator(".me-tab", { hasText: "收藏" }).click();
  ok((await owner.page.locator(".me-item", { hasText: "/e2e-doc" }).count()) === 1, "/me supports search, favorite and tab filtering");
  await owner.page.locator(".me-item", { hasText: "/e2e-doc" }).getByRole("button", { name: /打开/ }).click();
  await owner.page.waitForURL("**/e2e-doc");
  await waitShellReady(owner.page);
  ok(true, "/me opens the selected article");

  // =========================================================================
  step("7. Dark theme, mobile layout and visual QA screenshots");
  await owner.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(owner.page);
  await waitEditable(owner.page, true);
  await owner.page.waitForSelector(".path-title");
  await owner.page.locator('button[aria-label="切换到深色模式"]').first().click();
  await owner.page.waitForFunction(() => document.documentElement.classList.contains("dark"));
  await sleep(400);
  await owner.page.screenshot({ path: path.join(SHOTS, "10-dark-main.png") });
  ok(true, "dark theme toggles and persists class on <html>");
  await owner.page.waitForFunction(() => document.querySelectorAll(".toast").length === 0, { timeout: 8000 });
  await owner.page.setViewportSize({ width: 1440, height: 700 });
  await openSettings(owner.page);
  await owner.page.locator(".modal-card").waitFor({ state: "visible" });
  await sleep(450);
  await owner.page.screenshot({ path: path.join(SHOTS, "11-dark-settings.png") });
  await owner.page.setViewportSize({ width: 1440, height: 960 });
  await owner.page.locator(".modal-card").getByRole("button", { name: "关闭设置" }).click();
  await owner.page.locator(".modal-card").waitFor({ state: "detached" });
  await owner.page.locator('button[aria-label="切换到浅色模式"]').first().click();
  await owner.page.waitForFunction(() => !document.documentElement.classList.contains("dark"));

  // i18n: toggling language immediately translates UI strings and html lang.
  await openMore(owner.page);
  await chooseMenu(owner.page, /界面语言/);
  await owner.page.waitForFunction(() => document.documentElement.lang === "en");
  await sleep(300);
  const enInfo = await owner.page.evaluate(() => ({
    save: document.querySelector(".save-state")?.innerText || "",
    eyebrow: document.querySelector(".editor-eyebrow")?.innerText || "",
    copyLabel: document.querySelector(".header-copy-btn")?.getAttribute("aria-label"),
    boldLabel: document.querySelector(".editor-toolbar .tool-btn[aria-label='Bold']")?.getAttribute("aria-label"),
    stored: localStorage.getItem("coskrib-lang"),
  }));
  ok(
    enInfo.save.includes("Autosaved") &&
      enInfo.save.includes("Synced in real time") &&
      enInfo.eyebrow.includes("PUBLIC") &&
      enInfo.eyebrow.includes("PRIVACY") &&
      enInfo.copyLabel === "Copy link" &&
      enInfo.boldLabel === "Bold" &&
      enInfo.stored === "en",
    `interface language switch translates the editor UI to English and persists the choice (${JSON.stringify(enInfo)})`,
  );
  await owner.page.screenshot({ path: path.join(SHOTS, "10b-english-main.png") });
  await owner.page.locator('button[aria-label="More actions"]').click();
  await owner.page.getByRole("menuitem", { name: /Interface language/ }).click();
  await owner.page.waitForFunction(() => document.documentElement.lang === "zh-CN");
  await sleep(250);
  ok(
    (await owner.page.locator(".save-state").innerText()).includes("已自动保存") &&
      (await owner.page.locator(".header-copy-btn").getAttribute("aria-label")) === "复制链接",
    "language switch toggles back to Chinese cleanly",
  );

  // Fresh browser with en-US locale and no saved preference automatically uses English.
  const autoEn = await newSession("auto-en", { width: 1280, height: 900 }, { locale: "en-US" });
  await autoEn.page.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await waitShellReady(autoEn.page);
  await autoEn.page.waitForFunction(() => document.querySelector(".save-state")?.textContent.includes("Autosaved"), { timeout: 5000 });
  const autoEnInfo = await autoEn.page.evaluate(() => ({
    lang: document.documentElement.lang,
    dataLang: document.documentElement.dataset.lang,
    save: document.querySelector(".save-state")?.innerText || "",
    stored: localStorage.getItem("coskrib-lang"),
  }));
  ok(
    autoEnInfo.lang === "en" && autoEnInfo.dataLang === "en" && autoEnInfo.save.includes("Autosaved") && autoEnInfo.stored === null,
    "a fresh en-US browser automatically chooses English without saving a manual preference",
  );
  await autoEn.page.goto(`${BASE}/privacy`, { waitUntil: "domcontentloaded" });
  await autoEn.page.waitForSelector(".privacy-copy");
  ok(
    (await autoEn.page.locator(".bare-lang-btn").count()) === 1 &&
      (await autoEn.page.title()) === "Privacy · Coskrib",
    "non-article pages expose the language toggle and localize their title",
  );
  await autoEn.context.close();

  // SSE fallback: block WebSocket upgrades, verify read-only SSE sync + auto recovery.
  const fallback = await newSession("fallback", { width: 1440, height: 960 }, { screen: { width: 1280, height: 800 } });
  let blockWebSocket = true;
  await fallback.page.routeWebSocket(/\/ws$/, (ws) => {
    if (blockWebSocket) ws.close();
    else ws.connectToServer();
  });
  await fallback.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await fallback.page.waitForSelector(".ProseMirror", { timeout: 12000 });
  await fallback.page.waitForFunction(() => document.querySelector(".chip-live")?.classList.contains("live-fallback"), { timeout: 12000 });
  ok(true, "when WebSocket is unavailable the client automatically falls back to SSE (live-fallback state)");
  await fallback.page.waitForSelector(".mode-banner.fallback", { timeout: 5000 });
  await waitEditable(fallback.page, false);
  await waitText(fallback.page, "这是我们一起写的共享文档");
  ok(true, "SSE fallback receives the full live document while showing the read-only notice");
  ok((await fallback.page.locator(".chip-live").innerText()).includes("只读同步"), "header clearly labels SSE mode as read-only sync");
  await sleep(350);
  await fallback.page.screenshot({ path: path.join(SHOTS, "15-sse-fallback.png") });
  blockWebSocket = false;
  await fallback.page.waitForFunction(
    () =>
      document.querySelector(".chip-live")?.classList.contains("live-live") &&
      document.querySelector(".ProseMirror")?.getAttribute("contenteditable") === "true",
    { timeout: 16000 },
  );
  await fallback.page.waitForFunction(() => !document.querySelector(".mode-banner.fallback"), { timeout: 5000 });
  ok(true, "WebSocket reconnects in the background, closes SSE and restores editing automatically");
  await fallback.page.locator(".ProseMirror").click();
  await fallback.page.keyboard.press("Control+End");
  await fallback.page.keyboard.type(" 重连成功", { delay: 15 });
  await owner.page.waitForFunction(() => (document.querySelector(".ProseMirror")?.innerText || "").includes("重连成功"), { timeout: 8000 });
  ok(true, "editing works again after SSE → WebSocket recovery");
  await fallback.context.close();

  const mobile = await newSession("mobile", { width: 390, height: 844 }, { deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await mobile.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(mobile.page);
  await waitEditable(mobile.page, true);
  const overflow = await mobile.page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  ok(overflow <= 1, `mobile layout has no horizontal overflow (delta ${overflow}px)`);
  await sleep(500);
  const mobileWidths = await mobile.page.evaluate(() => {
    const h = document.querySelector(".site-header")?.getBoundingClientRect();
    const c = document.querySelector(".editor-sheet")?.getBoundingClientRect();
    return { headerW: h?.width || 0, cardW: c?.width || 0, headerX: h?.left || 0, cardX: c?.left || 0 };
  });
  ok(
    Math.abs(mobileWidths.headerW - mobileWidths.cardW) <= 1 && Math.abs(mobileWidths.headerX - mobileWidths.cardX) <= 1,
    "mobile header shares the editor card width",
  );
  const mobileTopHeader = await mobile.page.evaluate(() => {
    const header = document.querySelector(".site-header");
    const cs = getComputedStyle(header);
    const before = getComputedStyle(header, "::before");
    return {
      bg: cs.backgroundColor,
      border: cs.borderBottomWidth,
      blur: cs.backdropFilter,
      beforeOpacity: before.opacity,
      beforeWidth: before.width,
      vw: window.innerWidth,
    };
  });
  ok(
    mobileTopHeader.bg === "rgba(0, 0, 0, 0)" &&
      mobileTopHeader.border === "0px" &&
      (mobileTopHeader.blur === "none" || mobileTopHeader.blur === "") &&
      mobileTopHeader.beforeOpacity === "0" &&
      Math.abs(parseFloat(mobileTopHeader.beforeWidth) - mobileTopHeader.vw) <= 1,
    `mobile article header is fully transparent at rest with no border or blur (${JSON.stringify(mobileTopHeader)})`,
  );
  await mobile.page.locator(".ProseMirror").click();
  await mobile.page.keyboard.press("Control+End");
  await mobile.page.keyboard.type(" 手机端也顺手。", { delay: 20 });
  await mobile.page.waitForFunction(() => document.querySelector(".editor-footer")?.innerText.includes("已自动保存"), { timeout: 5000 });
  const toolbarPlacement = await mobile.page.evaluate(async () => {
    const root = document.querySelector(".ProseMirror");
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let node;
    let target = null;
    while ((node = walker.nextNode())) {
      if ((node.textContent || "").trim().length >= 4) {
        target = node;
        break;
      }
    }
    if (!target) return { ok: false, reason: "no text" };
    const range = document.createRange();
    range.setStart(target, 0);
    range.setEnd(target, Math.min(4, target.textContent.length));
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    document.dispatchEvent(new Event("selectionchange"));
    await new Promise((resolve) => setTimeout(resolve, 350));
    const toolbar = document.querySelector(".floating-toolbar");
    if (!toolbar) return { ok: false, reason: "toolbar missing" };
    const bar = toolbar.getBoundingClientRect();
    const rect = range.getClientRects()[0];
    const separated = bar.bottom <= rect.top - 4 || bar.top >= rect.bottom + 4;
    const inside = bar.left >= 0 && bar.right <= window.innerWidth + 1 && bar.top >= 0;
    return { ok: separated && inside, bar: { top: bar.top, bottom: bar.bottom, left: bar.left, right: bar.right }, rect: { top: rect.top, bottom: rect.bottom } };
  });
  ok(toolbarPlacement.ok, `mobile selection toolbar does not cover selected text and stays inside the viewport (${JSON.stringify(toolbarPlacement)})`);
  await sleep(350);
  await mobile.page.screenshot({ path: path.join(SHOTS, "12-mobile-main.png") });
  ok(await mobile.page.locator(".editor-toolbar").isVisible(), "mobile toolbar is visible");
  // Mobile keyboard dock: focusing the editor and shrinking the viewport (like IME
  // resize) swaps the top toolbar for a compact dock above the keyboard.
  await mobile.page.locator(".ProseMirror").click();
  await mobile.page.keyboard.press("Control+End");
  for (let i = 0; i < 28; i += 1) {
    await mobile.page.keyboard.press("Enter");
    await mobile.page.keyboard.type(`滚动行 ${i}`, { delay: 3 });
  }
  await waitText(mobile.page, "滚动行 27");
  await sleep(500);
  await mobile.page.setViewportSize({ width: 390, height: 520 });
  await sleep(400);
  const dockState = await mobile.page.evaluate(() => {
    const dock = document.querySelector(".mobile-format-dock");
    const toolbar = document.querySelector(".editor-toolbar");
    return {
      dockVisible: !!dock && getComputedStyle(dock).display === "flex",
      toolbarHidden: !!toolbar && getComputedStyle(toolbar).display === "none",
      dockBottom: dock ? Math.round(dock.getBoundingClientRect().bottom) : 0,
      viewportH: window.innerHeight,
      labels: dock ? Array.from(dock.querySelectorAll("button")).map((b) => b.getAttribute("aria-label")) : [],
    };
  });
  ok(
    dockState.dockVisible &&
      dockState.toolbarHidden &&
      Math.abs(dockState.dockBottom - dockState.viewportH) <= 2 &&
      ["加粗", "斜体", "下划线", "删除线", "链接", "插入图片"].every((label) => dockState.labels.includes(label)),
    `mobile editing docks a compact formatting toolbar directly above the keyboard and hides the top toolbar (${JSON.stringify(dockState)})`,
  );
  await mobile.page.screenshot({ path: path.join(SHOTS, "12b-mobile-keyboard-dock.png") });
  await mobile.page.setViewportSize({ width: 390, height: 844 });
  await sleep(400);
  await mobile.page.evaluate(() => window.scrollTo(0, 260));
  await sleep(350);
  const stickyInfo = await mobile.page.evaluate(() => {
    const header = document.querySelector(".site-header");
    const rect = header?.getBoundingClientRect();
    const cs = header ? getComputedStyle(header) : null;
    const before = header ? getComputedStyle(header, "::before") : null;
    return {
      stuck: !!header?.classList.contains("is-stuck"),
      top: Math.round(rect?.top ?? -1),
      height: Math.round(rect?.height ?? 0),
      scrollY: window.scrollY,
      bg: cs?.backgroundColor || "",
      blur: cs?.backdropFilter || "",
      beforeOpacity: before?.opacity || "",
      beforeWidth: before?.width || "",
      beforeBlur: before?.backdropFilter || "",
      headerCenter: rect ? rect.left + rect.width / 2 : -1,
      vw: window.innerWidth,
    };
  });
  ok(
    stickyInfo.scrollY > 48 &&
      stickyInfo.stuck &&
      Math.abs(stickyInfo.top) <= 1 &&
      stickyInfo.height <= 60 &&
      stickyInfo.bg === "rgba(0, 0, 0, 0)" &&
      stickyInfo.beforeOpacity === "1" &&
      Math.abs(parseFloat(stickyInfo.beforeWidth) - stickyInfo.vw) <= 1 &&
      Math.abs(stickyInfo.headerCenter - stickyInfo.vw / 2) <= 1 &&
      stickyInfo.beforeBlur.includes("blur"),
    `mobile stuck header shows a full-width glass background only after sticking (${JSON.stringify(stickyInfo)})`,
  );
  const jitterInfo = await mobile.page.evaluate(async () => {
    const header = document.querySelector(".site-header");
    let flips = 0;
    let last = header.classList.contains("is-stuck");
    const observer = new MutationObserver(() => {
      const current = header.classList.contains("is-stuck");
      if (current !== last) {
        flips += 1;
        last = current;
      }
    });
    observer.observe(header, { attributes: true, attributeFilter: ["class"] });
    const go = async (y) => {
      window.scrollTo(0, y);
      await new Promise((resolve) => setTimeout(resolve, 140));
      return header.classList.contains("is-stuck");
    };
    const at60 = await go(60);
    const at0 = await go(0);
    const at92 = await go(92);
    const at100 = await go(100);
    const back92 = await go(92);
    observer.disconnect();
    return { at60, at0, at92, at100, back92, flips };
  });
  ok(
    jitterInfo.at60 &&
      !jitterInfo.at0 &&
      !jitterInfo.at92 &&
      jitterInfo.at100 &&
      jitterInfo.back92 &&
      jitterInfo.flips <= 4,
    `sticky header uses hysteresis and does not flicker around the threshold (${JSON.stringify(jitterInfo)})`,
  );
  await mobile.page.evaluate(() => window.scrollTo(0, 0));
  await sleep(250);
  await openMore(mobile.page);
  await chooseMenu(mobile.page, /专注模式/);
  await mobile.page.waitForSelector(".focus-exit");
  await sleep(250);
  const focusMobile = await mobile.page.evaluate(() => {
    const btn = document.querySelector(".focus-exit")?.getBoundingClientRect();
    const card = document.querySelector(".editor-sheet")?.getBoundingClientRect();
    return {
      gap: btn && card ? Math.round(card.top - btn.bottom) : -1,
      overflow: document.documentElement.scrollWidth - window.innerWidth,
    };
  });
  ok(
    focusMobile.gap >= 8 && focusMobile.overflow <= 1,
    `mobile focus-mode exit button sits above the editor without overlap (gap ${focusMobile.gap}px)`,
  );
  await mobile.page.locator(".focus-exit").click();
  await mobile.page.waitForFunction(() => !document.querySelector(".workspace-shell.focus-mode"), { timeout: 3000 });
  await sleep(200);
  await mobile.page.locator(".more-trigger").click();
  await mobile.page.getByRole("menuitem", { name: /切换深浅主题/ }).click();
  await mobile.page.waitForFunction(() => document.documentElement.classList.contains("dark"));
  await sleep(300);
  await mobile.page.screenshot({ path: path.join(SHOTS, "13-mobile-dark.png") });

  // Mobile 文稿 (library) address opener + download subpanel + simplified article chrome.
  await mobile.page.goto(`${BASE}/library`, { waitUntil: "domcontentloaded" });
  await mobile.page.waitForSelector(".library-list", { timeout: 8000 });
  await mobile.page.waitForTimeout(500);
  const libraryInfo = await mobile.page.evaluate(() => ({
    title: document.title,
    overflow: document.documentElement.scrollWidth - window.innerWidth,
    hasMain: !!Array.from(document.querySelectorAll(".library-item-slug")).find((el) => el.textContent.trim() === "/main"),
    server: document.querySelector(".library-server")?.innerText || "",
    searchInputs: document.querySelectorAll(".library-search, .library-main input[type=search]").length,
    addressPlaceholder: document.querySelector(".library-address-input")?.getAttribute("placeholder") || "",
  }));
  ok(
    libraryInfo.title === "文稿 · Coskrib" &&
      libraryInfo.overflow <= 1 &&
      libraryInfo.hasMain &&
      libraryInfo.server.includes("当前服务器") &&
      libraryInfo.searchInputs === 0 &&
      libraryInfo.addressPlaceholder.includes("文稿地址"),
    `mobile 文稿 page replaces search with a 文稿地址 opener and lists documents without overflow (${JSON.stringify(libraryInfo)})`,
  );
  await mobile.page.locator(".library-head .icon-btn").click();
  await mobile.page.waitForSelector(".library-menu", { timeout: 3000 });
  const libraryMenuLabels = await mobile.page.locator(".library-menu button").allInnerTexts();
  ok(
    libraryMenuLabels.length === 3 &&
      ["回收站", "最近动态", "隐私说明"].every((label) => libraryMenuLabels.some((item) => item.includes(label))) &&
      !libraryMenuLabels.some((item) => item.includes("打开链接") || item.toLowerCase().includes("slug")),
    `文稿 More menu no longer duplicates the address opener (${JSON.stringify(libraryMenuLabels)})`,
  );
  await mobile.page.evaluate(() => history.back());
  await mobile.page.waitForSelector(".library-menu", { state: "detached", timeout: 3000 });
  ok(
    new URL(mobile.page.url()).pathname === "/library",
    "system back closes the 文稿 panel before leaving the page",
  );
  await mobile.page.locator(".library-address-input").fill("http://example.com/main");
  await mobile.page.locator(".library-address-open").click();
  await mobile.page.waitForSelector(".library-address-error", { timeout: 3000 });
  ok(
    (await mobile.page.locator(".library-address-error").innerText()).includes("只能打开当前服务器"),
    "文稿地址 rejects links from another server with a clear message",
  );
  await mobile.page.locator(".library-address-input").fill("/main");
  await mobile.page.locator(".library-address-open").click();
  await mobile.page.waitForURL("**/main", { timeout: 5000 });
  ok(true, "文稿地址 opens /main when the leading slash is included");

  await mobile.page.goto(`${BASE}/library`, { waitUntil: "domcontentloaded" });
  await mobile.page.waitForSelector(".library-list", { timeout: 8000 });
  await mobile.page.waitForTimeout(400);
  await mobile.page.locator(".library-item", { hasText: "/main" }).first().click();
  await mobile.page.waitForURL("**/main", { timeout: 5000 });
  await mobile.page.waitForSelector(".ProseMirror");
  await mobile.page.waitForFunction(() => document.querySelector(".chip-live")?.classList.contains("live-live"));
  await mobile.page.waitForTimeout(500);
  const mobileArticle = await mobile.page.evaluate(() => {
    const visibleActions = Array.from(document.querySelectorAll(".header-actions > *")).filter((el) => getComputedStyle(el).display !== "none");
    const visibleToolbarButtons = Array.from(document.querySelectorAll(".editor-toolbar .tool-btn")).filter((el) => getComputedStyle(el).display !== "none" && el.getBoundingClientRect().width > 0);
    const footerVisible = Array.from(document.querySelector(".editor-footer").children).filter((el) => getComputedStyle(el).display !== "none").map((el) => el.className);
    return {
      overflow: document.documentElement.scrollWidth - window.innerWidth,
      backVisible: getComputedStyle(document.querySelector(".mobile-back-btn")).display !== "none",
      brandHidden: getComputedStyle(document.querySelector(".header-brand")).display === "none",
      actions: visibleActions.map((el) => el.getAttribute("aria-label") || el.textContent.trim()),
      toolbarButtons: visibleToolbarButtons.length,
      presenceText: getComputedStyle(document.querySelector(".presence-text")).display,
      footerVisible,
      headerText: document.querySelector(".site-header").innerText.replace(/\s+/g, ""),
    };
  });
  ok(
    mobileArticle.overflow <= 1 &&
      mobileArticle.backVisible &&
      mobileArticle.brandHidden &&
      mobileArticle.actions.length === 1 &&
      mobileArticle.actions[0] === "更多操作" &&
      mobileArticle.toolbarButtons === 0 &&
      mobileArticle.presenceText === "none" &&
      mobileArticle.footerVisible.length === 1 &&
      mobileArticle.footerVisible[0].includes("save-state") &&
      mobileArticle.headerText.includes("/main"),
    `mobile article page is reduced to back + /slug + more, minimal presence and save-only footer (${JSON.stringify(mobileArticle)})`,
  );
  await mobile.page.locator(".more-trigger").click();
  await mobile.page.waitForSelector(".menu-content", { timeout: 3000 });
  const mobileMenuLabels = await mobile.page.locator(".menu-content").first().getByRole("menuitem").allInnerTexts();
  ok(
    ["评论", "复制链接", "切换深浅主题", "新建", "隐私说明"].every((label) =>
      mobileMenuLabels.some((item) => item.includes(label)),
    ),
    "mobile overflow menu contains comments, copy link, theme, new and privacy actions",
  );
  await mobile.page.locator(".menu-sub-trigger").click();
  await mobile.page.waitForSelector(".menu-download-panel", { timeout: 3000 });
  const mobileDownloadInfo = await mobile.page.evaluate(() => ({
    items: Array.from(document.querySelectorAll(".menu-download-panel [role=menuitem]")).map((el) => el.innerText.split("\n")[0]),
    mainItemsVisible: Array.from(document.querySelectorAll(".menu-content > [role=menuitem]")).filter((el) => el.getBoundingClientRect().width > 0).length,
  }));
  ok(
    mobileDownloadInfo.items.length === 5 &&
      ["Markdown", "纯文本", "网页", "PDF", "打包下载"].every((label) => mobileDownloadInfo.items.some((item) => item.includes(label))) &&
      mobileDownloadInfo.mainItemsVisible === 0,
    `mobile 下载 opens a separate secondary panel instead of expanding in place (${JSON.stringify(mobileDownloadInfo)})`,
  );
  await mobile.page.evaluate(() => history.back());
  await mobile.page.waitForSelector(".menu-download-panel", { state: "detached", timeout: 3000 });
  ok(
    (await mobile.page.locator(".menu-content").count()) === 1 &&
      new URL(mobile.page.url()).pathname === "/main",
    "system back from the download panel returns to the main More menu",
  );
  await mobile.page.evaluate(() => history.back());
  await mobile.page.waitForFunction(() => !document.querySelector(".menu-content"), { timeout: 3000 });
  ok(
    new URL(mobile.page.url()).pathname === "/main",
    "system back closes the More menu without leaving the article",
  );
  await mobile.page.locator(".mobile-back-btn").click();
  await mobile.page.waitForURL("**/library", { timeout: 5000 });
  ok(true, "mobile back button returns from the article to 文稿");

  // Mobile comment badge + live pulse on /e2e-doc (already has one comment).
  await mobile.page.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await waitShellReady(mobile.page);
  await waitEditable(mobile.page, true);
  await mobile.page.waitForSelector(".mobile-comment-btn", { timeout: 6000 });
  const commentCountBefore = Number(await mobile.page.locator(".mobile-comment-count").innerText());
  const postedFromMember = await member.page.evaluate(async () => {
    const res = await fetch("/api/articles/e2e-doc/comments", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ body: "E2E 移动端新评论动画" }),
    });
    return { status: res.status };
  });
  await mobile.page.waitForFunction(
    (previous) => Number(document.querySelector(".mobile-comment-count")?.textContent || 0) > previous,
    commentCountBefore,
    { timeout: 5000 },
  );
  const mobileCommentBadge = await mobile.page.evaluate(() => ({
    count: Number(document.querySelector(".mobile-comment-count")?.textContent || 0),
    pulsing: !!document.querySelector(".mobile-comment-count.is-pulsing"),
  }));
  ok(
    postedFromMember.status === 201 &&
      mobileCommentBadge.count === commentCountBefore + 1 &&
      mobileCommentBadge.pulsing,
    `mobile header shows existing comment count and plays a pulse when a remote comment arrives (${JSON.stringify(mobileCommentBadge)})`,
  );
  await mobile.page.locator(".mobile-comment-btn").click();
  await mobile.page.waitForSelector(".comments-panel", { timeout: 3000 });
  await mobile.page.evaluate(() => history.back());
  await mobile.page.waitForSelector(".comments-panel", { state: "detached", timeout: 3000 });
  ok(
    new URL(mobile.page.url()).pathname === "/e2e-doc",
    "system back closes the mobile comments panel before leaving the article",
  );

  await mobile.page.goto(`${BASE}/me`, { waitUntil: "domcontentloaded" });
  await mobile.page.waitForSelector(".me-page");
  await mobile.page.waitForTimeout(600);
  const mobileMe = await mobile.page.evaluate(() => ({
    overflow: document.documentElement.scrollWidth - window.innerWidth,
    articlesHidden: getComputedStyle(document.querySelector(".me-articles-card")).display === "none",
    columnsHidden: getComputedStyle(document.querySelector(".me-columns")).display === "none",
    nicknameHidden: getComputedStyle(document.querySelector(".me-nickname-form")).display === "none",
    recoverHidden: getComputedStyle(document.querySelector(".me-recover-card")).display === "none",
    bareRightHidden: getComputedStyle(document.querySelector(".bare-header-right")).display === "none",
    stats: Array.from(document.querySelectorAll(".me-mobile-stats div")).length,
    serverLine: document.querySelector(".me-server-line")?.innerText || "",
  }));
  ok(
    mobileMe.overflow <= 1 &&
      mobileMe.articlesHidden &&
      mobileMe.columnsHidden &&
      mobileMe.nicknameHidden &&
      mobileMe.recoverHidden &&
      mobileMe.bareRightHidden &&
      mobileMe.stats === 3 &&
      mobileMe.serverLine.includes("当前服务器"),
    `mobile 我的 page shows only current-server profile info and stats (${JSON.stringify(mobileMe)})`,
  );
  await mobile.page.locator(".me-edit-toggle").click();
  await sleep(200);
  ok(
    (await mobile.page.locator(".me-nickname-form").isVisible()) &&
      (await mobile.page.locator(".me-profile-actions").isVisible()),
    "mobile 编辑资料 reveals nickname and avatar controls on demand",
  );
  await mobile.page.screenshot({ path: path.join(SHOTS, "13b-mobile-me-edit.png") });
  await mobile.page.evaluate(() => history.back());
  await mobile.page.waitForFunction(() => !document.querySelector(".me-profile-card")?.classList.contains("editing"), { timeout: 3000 });
  ok(
    new URL(mobile.page.url()).pathname === "/me" &&
      (await mobile.page.locator(".me-nickname-form").isHidden()) &&
      (await mobile.page.locator(".me-profile-actions").isHidden()),
    "system back collapses 编辑资料 before leaving 我的",
  );
  await mobile.page.locator(".me-recover-toggle").click();
  await sleep(200);
  ok(await mobile.page.locator(".me-recover-card").isVisible(), "mobile 找回 Owner 权限 opens as a secondary panel");
  await mobile.page.evaluate(() => history.back());
  await mobile.page.waitForFunction(() => !document.querySelector(".me-recover-card")?.classList.contains("open"), { timeout: 3000 });
  ok(
    new URL(mobile.page.url()).pathname === "/me" &&
      (await mobile.page.locator(".me-recover-card").isHidden()),
    "system back closes 找回 Owner 权限 before leaving 我的",
  );  await mobile.context.close();

  // Narrow 320px sticky header must not crush the brand/title, even with outline chip.
  const narrow = await newSession("narrow", { width: 320, height: 800 }, { deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await narrow.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(narrow.page);
  await waitEditable(narrow.page, true);
  await narrow.page.locator(".ProseMirror").click();
  await narrow.page.keyboard.press("Control+End");
  await narrow.page.keyboard.press("Enter");
  await narrow.page.keyboard.type("# 极窄屏标题", { delay: 15 });
  await narrow.page.waitForFunction(() => (document.querySelector(".ProseMirror")?.innerText || "").includes("极窄屏标题"), { timeout: 5000 });
  await sleep(700);
  await narrow.page.evaluate(() => window.scrollTo(0, 400));
  await sleep(450);
  const narrowHeader = await narrow.page.evaluate(() => {
    const header = document.querySelector(".site-header");
    const rect = header?.getBoundingClientRect();
    const left = document.querySelector(".header-left")?.getBoundingClientRect();
    const actions = document.querySelector(".header-actions")?.getBoundingClientRect();
    const title = document.querySelector(".path-title")?.getBoundingClientRect();
    const back = document.querySelector(".mobile-back-btn");
    const brand = document.querySelector(".header-brand");
    return {
      stuck: !!header?.classList.contains("is-stuck"),
      scrollY: window.scrollY,
      headerH: Math.round(rect?.height || 0),
      backVisible: !!back && getComputedStyle(back).display !== "none",
      brandHidden: !brand || getComputedStyle(brand).display === "none",
      titleW: Math.round(title?.width || 0),
      overlap: left && actions ? Math.round(left.right - actions.left) : 999,
      overflow: document.documentElement.scrollWidth - window.innerWidth,
    };
  });
  ok(
    narrowHeader.stuck &&
      narrowHeader.backVisible &&
      narrowHeader.brandHidden &&
      narrowHeader.titleW >= 50 &&
      narrowHeader.overlap <= 0 &&
      narrowHeader.overflow <= 1,
    `320px sticky header keeps back/slug/more visible with no overlap (${JSON.stringify(narrowHeader)})`,
  );
  await narrow.page.screenshot({ path: path.join(SHOTS, "12c-mobile-320-stuck.png") });
  await narrow.context.close();

  // English mobile header keeps every action in one row.
  const enMobile = await newSession("en-mobile", { width: 390, height: 844 }, { deviceScaleFactor: 2, isMobile: true, hasTouch: true, locale: "en-US" });
  await enMobile.page.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await waitShellReady(enMobile.page);
  await sleep(600);
  const enMobileHeader = await enMobile.page.evaluate(() => {
    const header = document.querySelector(".site-header")?.getBoundingClientRect();
    const actions = document.querySelector(".header-actions")?.getBoundingClientRect();
    return {
      lang: document.documentElement.lang,
      headerH: Math.round(header?.height || 0),
      actionsH: Math.round(actions?.height || 0),
      overflow: document.documentElement.scrollWidth - window.innerWidth,
    };
  });
  ok(
    enMobileHeader.lang === "en" &&
      enMobileHeader.actionsH <= 40 &&
      enMobileHeader.headerH <= 115 &&
      enMobileHeader.overflow <= 1,
    `English mobile header keeps its actions on one row (${JSON.stringify(enMobileHeader)})`,
  );
  await enMobile.page.screenshot({ path: path.join(SHOTS, "12d-mobile-english.png") });
  await enMobile.context.close();

  // Loading screen cross-fades into the app instead of flashing away.
  const transitionCtx = await browser.newContext({ viewport: { width: 390, height: 844 }, locale: "zh-CN" });
  const transitionPage = await transitionCtx.newPage();
  await transitionPage.route("**/api/identity", async (route) => {
    await sleep(350);
    await route.continue();
  });
  await transitionPage.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await transitionPage.waitForSelector(".app-loader .loading-card", { timeout: 3000 });
  const loaderEarly = await transitionPage.evaluate(() => ({
    loader: !!document.querySelector(".app-loader"),
    stageReady: !!document.querySelector(".route-stage.is-ready"),
  }));
  await transitionPage.waitForSelector(".app-loader", { state: "detached", timeout: 6000 });
  const loaderDone = await transitionPage.evaluate(() => ({
    loader: !!document.querySelector(".app-loader"),
    stageReady: !!document.querySelector(".route-stage.is-ready"),
    stageOpacity: document.querySelector(".route-stage") ? getComputedStyle(document.querySelector(".route-stage")).opacity : "",
  }));
  ok(
    loaderEarly.loader &&
      !loaderEarly.stageReady &&
      !loaderDone.loader &&
      loaderDone.stageReady &&
      loaderDone.stageOpacity === "1",
    `loading screen covers startup then fades into an already-rendered route (${JSON.stringify({ loaderEarly, loaderDone })})`,
  );
  await transitionCtx.close();

  // =========================================================================
  step("7b. Admin console: overview, documents, trash, identities, logs and settings");
  const adminSession = await newSession("admin", { width: 1360, height: 900 });
  const adminPage = adminSession.page;
  await adminPage.goto(`${BASE}/admin`, { waitUntil: "domcontentloaded" });
  await adminPage.waitForSelector(".admin-login-form", { timeout: 8000 });
  ok(
    (await adminPage.locator(".admin-page .bare-header .brand-glyph").innerText()) === "Co",
    "admin header uses the aligned Co brand mark",
  );
  await adminPage.locator('input[aria-label="管理员密钥"]').fill(ADMIN_TOKEN);
  await adminPage.getByRole("button", { name: "登录", exact: true }).click();
  await adminPage.waitForSelector(".admin-tabs", { timeout: 8000 });
  ok(
    (await adminPage.locator(".admin-tab").allInnerTexts()).length === 6 &&
      (await adminPage.locator(".admin-stats > div").count()) >= 8,
    "admin login opens a six-section console with expanded overview stats",
  );

  const createdTemp = await adminPage.evaluate(async () => {
    const res = await fetch("/api/articles", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ slug: "admin-tmp", visibility: "public" }),
    });
    return { status: res.status, text: await res.text() };
  });
  ok(createdTemp.status === 200 || createdTemp.status === 201, `admin test article can be created (${createdTemp.status})`);

  await adminPage.locator(".admin-tab", { hasText: "文稿管理" }).click();
  await adminPage.locator(".admin-toolbar .admin-search input").fill("admin-tmp");
  await adminPage.locator(".admin-toolbar").getByRole("button", { name: "搜索" }).click();
  await adminPage.locator(".admin-data-table tbody tr", { hasText: "/admin-tmp" }).waitFor({ state: "visible", timeout: 5000 });
  const adminRow = adminPage.locator(".admin-data-table tbody tr", { hasText: "/admin-tmp" }).first();
  ok(
    (await adminRow.innerText()).includes("公开") && (await adminRow.locator("a.admin-link").count()) === 1,
    "admin documents table supports search and opens active documents",
  );
  await adminRow.getByRole("button", { name: "删除" }).click();
  await adminRow.locator(".admin-confirm-text").waitFor({ state: "visible" });
  await adminRow.getByRole("button", { name: "确认删除" }).click();
  await adminPage.waitForFunction(() => Array.from(document.querySelectorAll(".toast")).some((el) => el.textContent.includes("已移入回收站")), { timeout: 5000 });
  await adminPage.locator(".admin-data-table tbody tr", { hasText: "/admin-tmp" }).waitFor({ state: "detached", timeout: 5000 });
  ok(true, "admin can soft-delete a document after inline confirmation");

  await adminPage.locator(".admin-tab", { hasText: "回收站" }).click();
  const trashRow = adminPage.locator(".admin-data-table tbody tr", { hasText: "/admin-tmp" }).first();
  await trashRow.waitFor({ state: "visible", timeout: 5000 });
  await trashRow.getByRole("button", { name: "恢复" }).click();
  await adminPage.waitForFunction(() => Array.from(document.querySelectorAll(".toast")).some((el) => el.textContent.includes("已恢复 /admin-tmp")), { timeout: 5000 });
  await adminPage.locator(".admin-data-table tbody tr", { hasText: "/admin-tmp" }).waitFor({ state: "detached", timeout: 5000 });
  ok(true, "admin trash lists deleted documents and restores them");

  await adminPage.locator(".admin-tab", { hasText: "身份" }).click();
  await adminPage.locator(".admin-data-table tbody tr").first().waitFor({ state: "visible", timeout: 5000 });
  await adminPage.locator(".admin-toolbar .admin-search input").fill(memberName || "Anon");
  await adminPage.locator(".admin-toolbar").getByRole("button", { name: "搜索" }).click();
  await sleep(250);
  const identityFiltered = await adminPage.locator(".admin-data-table tbody tr").count();
  await adminPage.locator(".admin-toolbar .admin-search input").fill("");
  await adminPage.locator(".admin-toolbar").getByRole("button", { name: "搜索" }).click();
  await sleep(250);
  const identityTotal = await adminPage.locator(".admin-data-table tbody tr").count();
  ok(
    identityTotal >= 2 && identityFiltered >= 1 && identityFiltered <= identityTotal,
    `admin identities tab lists identities with search (${identityFiltered}/${identityTotal})`,
  );

  await adminPage.locator(".admin-tab", { hasText: "日志" }).click();
  await adminPage.locator(".admin-log-table tbody tr").first().waitFor({ state: "visible", timeout: 5000 });
  await adminPage.getByLabel("事件类型").selectOption("admin_login");
  await adminPage.waitForFunction(() => document.querySelector(".admin-log-table tbody")?.innerText.includes("管理员登录"), { timeout: 5000 });
  await adminPage.getByLabel("严重级别").selectOption("info");
  await adminPage.locator(".admin-toolbar .admin-search input").fill("admin");
  await adminPage.locator(".admin-toolbar").getByRole("button", { name: "筛选" }).click();
  await adminPage.waitForFunction(() => document.querySelector(".admin-log-table tbody")?.innerText.includes("管理员登录"), { timeout: 5000 });
  const logPager = await adminPage.locator(".admin-pagination").innerText();
  ok(
    /1–\d+ \/ \d+/.test(logPager.replace(/\n/g, " ")),
    `admin logs support event, severity, search and pagination (${logPager.replace(/\n/g, " ")})`,
  );
  await adminPage.getByLabel("事件类型").selectOption("");
  await adminPage.getByLabel("严重级别").selectOption("");
  await adminPage.locator(".admin-toolbar .admin-search input").fill("");
  await adminPage.locator(".admin-toolbar").getByRole("button", { name: "筛选" }).click();
  await sleep(200);

  await adminPage.locator(".admin-tab", { hasText: "全站设置" }).click();
  const accentInput = adminPage.locator(".admin-color-row input[type=text]");
  await accentInput.fill("red");
  await adminPage.getByRole("button", { name: "保存全站设置" }).click();
  await adminPage.locator(".state-card .form-error").waitFor({ state: "visible", timeout: 3000 });
  ok(
    (await adminPage.locator(".state-card .form-error").innerText()).includes("主题强调色需为"),
    "admin settings validate accent color before saving",
  );
  await accentInput.fill("#c25430");
  await adminPage.getByRole("button", { name: "保存全站设置" }).click();
  await adminPage.waitForFunction(() => Array.from(document.querySelectorAll(".toast")).some((el) => el.textContent.includes("设置已保存")), { timeout: 5000 });
  ok(true, "admin settings save valid grouped settings");
  await adminPage.screenshot({ path: path.join(SHOTS, "16-admin-console.png") });

  await adminPage.getByRole("button", { name: "退出" }).click();
  await adminPage.waitForSelector(".admin-login-form", { timeout: 5000 });
  ok(true, "admin can log out back to the login screen");
  await adminSession.context.close();

  // =========================================================================
  step("7c. Fresh library defaults to /main; mobile IME composition survives remote deletes");
  const freshLib = await newSession("fresh-lib", { width: 390, height: 844 }, { screen: { width: 389, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await freshLib.page.goto(`${BASE}/library`, { waitUntil: "domcontentloaded" });
  await freshLib.page.waitForSelector(".library-list", { timeout: 8000 });
  await sleep(350);
  const freshLibInfo = await freshLib.page.evaluate(() => ({
    items: Array.from(document.querySelectorAll(".library-item-slug")).map((el) => el.textContent.trim()),
    times: document.querySelectorAll(".library-item-time").length,
  }));
  ok(
    freshLibInfo.items.length === 1 && freshLibInfo.items[0] === "/main" && freshLibInfo.times === 0,
    `fresh library always includes /main without a subtitle (${JSON.stringify(freshLibInfo)})`,
  );
  await freshLib.page.locator(".library-item").first().click();
  await freshLib.page.waitForURL("**/main", { timeout: 5000 });
  await freshLib.page.waitForSelector(".ProseMirror");
  ok(true, "default /main entry opens the main document");
  await freshLib.context.close();

  const createdImeDoc = await owner.page.evaluate(async () => {
    const res = await fetch("/api/articles", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ slug: "ime-test", visibility: "public" }),
    });
    return { status: res.status };
  });
  ok(createdImeDoc.status === 201, `IME regression article created (${createdImeDoc.status})`);
  const imeA = await newSession("ime-a", { width: 390, height: 844 }, { deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await imeA.page.goto(`${BASE}/ime-test`, { waitUntil: "domcontentloaded" });
  await waitShellReady(imeA.page);
  await waitEditable(imeA.page, true);
  await imeA.page.locator(".ProseMirror").click();
  await imeA.page.keyboard.insertText("AAAA BBBB CCCC DDDD EEEE FFFF GGGG HHHH IIII JJJJ");
  await imeA.page.waitForFunction(() => document.querySelector(".editor-footer")?.innerText.includes("已自动保存"), { timeout: 5000 });
  const imeB = await newSession("ime-b", { width: 393, height: 844 }, { deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await imeB.page.goto(`${BASE}/ime-test`, { waitUntil: "domcontentloaded" });
  await waitShellReady(imeB.page);
  await waitEditable(imeB.page, true);
  await imeA.page.locator(".ProseMirror").click();
  await imeA.page.keyboard.press("Control+End");
  await imeB.page.locator(".ProseMirror").click();
  await imeB.page.keyboard.press("Control+End");
  await imeB.page.evaluate(() => {
    window.__imeEvents = [];
    const pm = document.querySelector(".ProseMirror");
    pm.addEventListener("compositionstart", () => window.__imeEvents.push("start"));
    pm.addEventListener("compositionend", (event) => window.__imeEvents.push(`end:${event.data || ""}`));
  });
  const imeCdp = await imeB.context.newCDPSession(imeB.page);
  const imeDelete = (async () => {
    await sleep(60);
    for (let i = 0; i < 10; i += 1) {
      await imeA.page.keyboard.press("Backspace");
      await sleep(20);
    }
  })();
  await sleep(80);
  await imeCdp.send("Input.imeSetComposition", { text: "nihao", selectionStart: 5, selectionEnd: 5 });
  await sleep(500);
  const midOwnerText = await imeA.page.evaluate(() => document.querySelector(".ProseMirror")?.innerText || "");
  const midServerDoc = await imeA.page.evaluate(async () => {
    const res = await fetch("/api/articles/ime-test");
    return (await res.json()).document;
  });
  await sleep(100);
  await imeCdp.send("Input.insertText", { text: "你好" });
  await Promise.allSettled([imeDelete]);
  await sleep(600);
  const imeBResult = await imeB.page.evaluate(() => ({
    text: document.querySelector(".ProseMirror")?.innerText || "",
    active: document.activeElement === document.querySelector(".ProseMirror"),
    events: window.__imeEvents || [],
  }));
  const imeAText = await imeA.page.evaluate(() => document.querySelector(".ProseMirror")?.innerText || "");
  ok(
    imeBResult.events.some((event) => event.startsWith("end:")) && imeBResult.active,
    `mobile IME composition completes and keeps focus during concurrent remote deletions (${JSON.stringify(imeBResult.events)})`,
  );
  ok(
    imeBResult.text.includes("你好") && imeAText.includes("你好"),
    `composed text survives remote deletes and converges to both clients (${JSON.stringify({ b: imeBResult.text.slice(0, 60), a: imeAText.slice(0, 60) })})`,
  );
  ok(
    !midOwnerText.includes("nihao"),
    "intermediate IME composition text is not broadcast to peers before compositionend",
  );
  ok(
    !midServerDoc.markdown.includes("nihao") && !midServerDoc.text.includes("nihao"),
    "long IME composition does not flush intermediate text into persisted Markdown snapshots",
  );
  await imeA.context.close();
  await imeB.context.close();

  // =========================================================================
  step("8. Owner deletes the article; everyone is redirected and 404 is served");
  await owner.page.bringToFront();
  await owner.page.goto(`${BASE}/e2e-doc`, { waitUntil: "domcontentloaded" });
  await waitShellReady(owner.page);
  await waitEditable(owner.page, true);
  await sleep(500);
  await owner.page.locator('button[aria-label="更多操作"]').click();
  await owner.page.getByRole("menuitem", { name: "删除文章" }).click();
  const deleteDialog = owner.page.locator(".modal-card", { hasText: "删除这篇文章" });
  await deleteDialog.waitFor({ state: "visible" });
  const deleteBtn = deleteDialog.getByRole("button", { name: /永久删除/ });
  ok(await deleteBtn.isDisabled(), "delete button stays disabled until the slug is typed");
  await deleteDialog.locator("#delete-confirm").fill("wrong-slug");
  ok(await deleteBtn.isDisabled(), "wrong confirmation keeps delete disabled");
  await deleteDialog.locator("#delete-confirm").fill("e2e-doc");
  await sleep(350);
  await owner.page.screenshot({ path: path.join(SHOTS, "14-delete-confirm.png") });
  await deleteBtn.click();
  await owner.page.waitForURL("**/main", { timeout: 8000 });
  ok(true, "owner is redirected to /main after deleting");
  await member.page.waitForURL("**/main", { timeout: 8000 });
  ok(true, "connected member is redirected to /main when the article is deleted");
  // The newcomer was sitting on the PIN gate (revoked earlier and never
  // re-entered after the article became public again), so it has no live
  // channel; reloading now yields the 404 state.
  await newcomer.page.reload({ waitUntil: "domcontentloaded" });
  await newcomer.page.waitForFunction(() => document.body.innerText.includes("这张纸还不存在"), { timeout: 8000 });
  ok(true, "visitors without a live channel see the 404 page for a deleted article");
  const gone = await fetch(`${BASE}/e2e-doc`);
  ok(gone.status === 404 && (await gone.text()).includes("这张纸不存在"), "deleted article returns 404 and is removed from SEO");
  const sitemapAfter = await (await fetch(`${BASE}/sitemap.xml`)).text();
  ok(!sitemapAfter.includes("e2e-doc") && sitemapAfter.includes("/main</loc>"), "deleted article is removed from sitemap");
  await newcomer.context.close();

  // =========================================================================
  await sleep(600);
  if (problems.length > 0) {
    console.log("\nConsole / page problems:");
    for (const p of problems) console.log("  -", p);
    throw new Error(`${problems.length} browser console/page problem(s) detected`);
  }
  console.log(`\nALL E2E CHECKS PASSED (${passes.length} assertions, 0 console errors)`);
} catch (error) {
  console.error("\nE2E FAILED:", error.message);
  for (const [name, session] of Object.entries({ owner, member })) {
    try {
      await session.page.screenshot({ path: path.join(SHOTS, `failure-${name}.png`) });
      console.log(`saved failure-${name}.png`);
    } catch {
      // ignore
    }
  }
  console.log("Browser problems so far:", problems.slice(-8));
  process.exitCode = 1;
} finally {
  await browser.close();
}
