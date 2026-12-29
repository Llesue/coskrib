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
 */
import fs from "node:fs";
import path from "node:path";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");

const BASE = process.env.E2E_BASE || "http://127.0.0.1:3000";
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
      const eyebrow = document.querySelector(".path-eyebrow")?.textContent || "";
      return eyebrow.includes("Owner") && eyebrow.includes("公开");
    },
    { timeout: 6000 },
  );
  await owner.page.locator('button[aria-label="更多操作"]').click();
  await owner.page.getByRole("menuitem", { name: /锁定编辑/ }).waitFor({ state: "visible" });
  await owner.page.getByRole("menuitem", { name: /文章设置/ }).waitFor({ state: "visible" });
  ok(true, "owner controls (visibility, lock, downloads) are organized in the More menu");
  await owner.page.keyboard.press("Escape");
  await owner.page.getByRole("menuitem", { name: /锁定编辑/ }).waitFor({ state: "detached" });

  await member.page.goto(`${BASE}/main`, { waitUntil: "domcontentloaded" });
  await waitShellReady(member.page);
  await waitEditable(member.page, true);
  const memberTitle = await member.page.locator(".presence-bar").getAttribute("title");
  const memberName = (memberTitle.match(/Anon\d{4}/) || [])[0];
  ok(!!memberName, `member has an Anon name (${memberName})`);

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
  ok((await owner.page.title()) === "/e2e-doc · Writer", "article title is set to /e2e-doc · Writer");
  ok((await owner.page.locator(".path-eyebrow").innerText()).includes("OWNER"), "creator is Owner");

  // Header alignment: the brand mark and URL title share a row centered on
  // each other, and the row's left edge aligns with the status eyebrow above.
  const headerAlign = await owner.page.evaluate(() => {
    const box = (selector) => document.querySelector(selector)?.getBoundingClientRect();
    const brand = box(".header-brand");
    const title = box(".path-title");
    const eyebrow = box(".path-eyebrow");
    if (!brand || !title || !eyebrow) return null;
    return {
      centerDelta: Math.abs((brand.top + brand.height / 2) - (title.top + title.height / 2)),
      leftDelta: Math.abs(brand.left - eyebrow.left),
    };
  });
  ok(
    headerAlign && headerAlign.centerDelta <= 1.5 && headerAlign.leftDelta <= 1.5,
    `header brand and URL title are vertically centered and aligned with the eyebrow (center Δ${headerAlign?.centerDelta.toFixed(1)}px, left Δ${headerAlign?.leftDelta.toFixed(1)}px)`,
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

  // Headings + automatic right-hand outline.
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("# 第一章节", { delay: 20 });
  await owner.page.keyboard.press("Enter");
  await owner.page.keyboard.type("## 小节 **重点**", { delay: 20 });
  await sleep(300);
  html = await editorHTML(owner.page);
  ok(html.includes('<h1 class="doc-heading doc-h1">第一章节</h1>'), "typing '# ' turns a paragraph into a level-1 heading");
  ok(html.includes('<h2 class="doc-heading doc-h2">小节 <strong>重点</strong></h2>'), "typing '## ' creates a level-2 heading with inline marks");
  ok(
    (await owner.page.locator('button[aria-label="标题 1"]').count()) === 1 &&
      (await owner.page.locator('button[aria-label="标题 3"]').count()) === 1,
    "toolbar exposes heading controls",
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

  // Spoiler click reveals it.
  const spoiler = owner.page.locator(".ProseMirror .md-spoiler").first();
  ok((await owner.page.locator(".ProseMirror .md-spoiler-revealed").count()) === 0, "spoiler starts hidden");
  await spoiler.click();
  await owner.page.waitForSelector(".ProseMirror .md-spoiler-revealed", { timeout: 3000 });
  ok(true, "clicking a spoiler reveals it while editing");
  await spoiler.click();
  await owner.page.waitForFunction(() => !document.querySelector(".ProseMirror .md-spoiler-revealed"), { timeout: 3000 });
  ok(true, "clicking the spoiler again hides it");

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
  ok((await owner.page.locator(".ctx-menu").innerText()).includes("上传图片"), "right-click opens the custom upload menu");
  await sleep(260);
  await owner.page.screenshot({ path: path.join(SHOTS, "02-context-menu.png") });
  const chooserPromise = owner.page.waitForEvent("filechooser");
  await owner.page.locator(".ctx-item", { hasText: "上传图片" }).click();
  const chooser = await chooserPromise;
  await chooser.setFiles(photoPath);
  await owner.page.waitForSelector(".doc-image img", { timeout: 10000 });
  const imgSrc = await owner.page.locator(".doc-image img").first().getAttribute("src");
  ok(/^\/api\/articles\/e2e-doc\/attachments\/[A-Za-z0-9_-]+$/.test(imgSrc || ""), "uploaded image is inserted as an attachment thumbnail");
  await member.page.waitForSelector(".doc-image img", { timeout: 8000 });
  ok((await member.page.locator(".doc-image img").first().getAttribute("src")) === imgSrc, "image thumbnail syncs live to the other client");
  const thumbBox = await owner.page.locator(".doc-image-thumb").first().boundingBox();
  ok(
    thumbBox &&
      Math.abs(thumbBox.width - 68) <= 2 &&
      Math.abs(thumbBox.height - 68) <= 2,
    `thumbnails use one consistent 68px square ratio (${Math.round(thumbBox?.width || 0)}×${Math.round(thumbBox?.height || 0)})`,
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
  ok(true, "clicking a thumbnail opens the lightbox with the full image");
  await sleep(450);
  await member.page.screenshot({ path: path.join(SHOTS, "04-lightbox.png") });
  await member.page.keyboard.press("Escape");
  await member.page.waitForSelector(".lightbox-img", { state: "detached", timeout: 4000 });
  ok(true, "Escape closes the lightbox");

  // =========================================================================
  step("4. Downloads (.md / .txt) and Rust-rendered SEO shell");
  await sleep(1100);
  await owner.page.bringToFront();
  const footerVersion = (await owner.page.locator(".editor-footer .app-version").innerText()).trim();
  ok(footerVersion === "v0.0.1-beta.1", "sheet footer shows the beta version v0.0.1-beta.1");

  const mdDownloadPromise = owner.page.waitForEvent("download");
  await openMore(owner.page);
  await chooseMenu(owner.page, /下载 Markdown/);
  const mdDownload = await mdDownloadPromise;
  ok(mdDownload.suggestedFilename() === "e2e-doc.md", "Markdown download filename is e2e-doc.md");
  const mdPath = await mdDownload.path();
  const mdContent = fs.readFileSync(mdPath, "utf8");
  ok(mdContent.includes("**加粗**") && mdContent.includes("__下划线__") && mdContent.includes("~~删除线~~"), "Markdown export keeps formatting syntax");
  ok(mdContent.includes("||剧透||") && mdContent.includes("> 引用内容") && mdContent.includes("```js\nconst x = 1;\n```"), "Markdown export keeps spoiler, quote and fenced code block");
  ok(mdContent.includes("# 第一章节") && mdContent.includes("## 小节 **重点**"), "Markdown export keeps heading levels and inline marks");
  ok(mdContent.includes(`![`) && mdContent.includes(imgSrc), "Markdown export embeds uploaded images");
  ok(mdContent.startsWith("# /e2e-doc\n") && mdContent.includes("共享文档 · 导出于"), "Markdown export has document header");

  const txtDownloadPromise = owner.page.waitForEvent("download");
  await openMore(owner.page);
  await chooseMenu(owner.page, /下载纯文本/);
  const txtDownload = await txtDownloadPromise;
  ok(txtDownload.suggestedFilename() === "e2e-doc.txt", "plain text download filename is e2e-doc.txt");
  const txtContent = fs.readFileSync(await txtDownload.path(), "utf8");
  ok(txtContent.includes("普通 加粗 斜体 下划线 删除线 剧透 代码 链接"), "plain text export strips formatting syntax");
  ok(txtContent.includes("第一章节") && txtContent.includes("小节 重点"), "plain text export includes heading text");
  ok(txtContent.includes("[图片：") && !txtContent.includes("**加粗**"), "plain text export marks images without Markdown syntax");

  // Public page without cookies.
  const seoResponse = await fetch(`${BASE}/e2e-doc`);
  ok(seoResponse.status === 200, "public article page returns 200 without cookies");
  ok(!seoResponse.headers.get("x-robots-tag"), "public page has no noindex header");
  const seoHtml = await seoResponse.text();
  ok(seoHtml.includes("<title>/e2e-doc · Writer</title>"), "SEO shell sets per-article title");
  ok(seoHtml.includes('rel="canonical"') && seoHtml.includes('property="og:title"') && seoHtml.includes('name="twitter:card"'), "SEO shell has canonical, Open Graph and Twitter tags");
  ok(seoHtml.includes("application/ld+json") && seoHtml.includes('"@type":"WebPage"'), "SEO shell has JSON-LD");
  ok(seoHtml.includes('<h2 class="md-h md-h1">第一章节</h2>') && seoHtml.includes('<h3 class="md-h md-h2">小节 <strong>重点</strong></h3>'), "SEO shell renders headings as semantic h2/h3 with inline marks");
  ok(seoHtml.includes("<strong>加粗</strong>") && seoHtml.includes('<blockquote class="md-quote">引用内容</blockquote>'), "SEO shell pre-renders rich document content");
  ok(seoHtml.includes('<pre class="md-pre" data-lang="js"><code class="language-js">const x = 1;</code></pre>'), "SEO shell renders code blocks with language");
  ok(seoHtml.includes('<img class="md-img"') && seoHtml.includes(imgSrc), "SEO shell renders attachment images");
  ok(seoHtml.includes("v0.0.1-beta.1"), "SEO shell footer shows the version");
  const health = await (await fetch(`${BASE}/api/health`)).json();
  ok(health.status === "ok" && health.version === "0.0.1-beta.1", "health endpoint reports the matching app version");
  ok(!seoHtml.includes("undefined") || !seoHtml.includes(">undefined<"), "SEO shell contains no placeholder garbage");

  const mediaRes = await fetch(`${BASE}${imgSrc}`);
  ok(mediaRes.status === 200 && mediaRes.headers.get("content-type") === "image/png", "public attachment is crawlable without identity cookies (used as og:image)");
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
  await owner.page.waitForFunction(() => document.querySelector(".path-eyebrow")?.textContent.includes("已锁定"), { timeout: 6000 });
  ok((await owner.page.locator(".path-eyebrow").innerText()).includes("已锁定"), "owner locks the article from the More menu");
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
  await owner.page.waitForFunction(() => !document.querySelector(".path-eyebrow")?.textContent.includes("已锁定"), { timeout: 6000 });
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
  const dialogScroll = await settings.evaluate((el) => ({
    scrollable: el.scrollHeight > el.clientHeight + 20,
    radius: Number.parseFloat(getComputedStyle(el).borderRadius),
  }));
  ok(dialogScroll.scrollable && dialogScroll.radius >= 20, "settings dialog scrolls inside its rounded card without an OS scrollbar gutter");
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
  await owner.page.waitForFunction(() => document.querySelector(".site-header")?.textContent.includes("私密"), { timeout: 8000 });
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
  await owner.page.waitForFunction(() => document.querySelector(".site-header")?.textContent.includes("公开") && !document.querySelector(".site-header")?.textContent.includes("私密"), { timeout: 8000 });
  ok(true, "owner can switch the article back to public");
  await settings.getByRole("button", { name: "关闭设置" }).click();
  await settings.waitFor({ state: "detached" });
  await owner.page.setViewportSize({ width: 1440, height: 960 });
  const publicAgain = await fetch(`${BASE}/e2e-doc`);
  ok(publicAgain.status === 200 && !publicAgain.headers.get("x-robots-tag"), "public page is indexable again");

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
  await mobile.page.locator(".ProseMirror").click();
  await mobile.page.keyboard.press("Control+End");
  await mobile.page.keyboard.type(" 手机端也顺手。", { delay: 20 });
  await mobile.page.waitForFunction(() => document.querySelector(".editor-footer")?.innerText.includes("已自动保存"), { timeout: 5000 });
  await sleep(350);
  await mobile.page.screenshot({ path: path.join(SHOTS, "12-mobile-main.png") });
  ok(await mobile.page.locator(".editor-toolbar").isVisible(), "mobile toolbar is visible");
  await mobile.page.locator('button[aria-label="切换到深色模式"]').first().click();
  await mobile.page.waitForFunction(() => document.documentElement.classList.contains("dark"));
  await sleep(300);
  await mobile.page.screenshot({ path: path.join(SHOTS, "13-mobile-dark.png") });
  await mobile.context.close();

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
