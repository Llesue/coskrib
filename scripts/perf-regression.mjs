/**
 * Standalone Playwright performance regression benchmark for Writer.
 *
 * Requirements:
 *   - a running Writer server (default http://127.0.0.1:3000)
 *   - Playwright with Chromium available (local or via PLAYWRIGHT_MODULE)
 *
 * Environment:
 *   E2E_BASE                base URL (default http://127.0.0.1:3000)
 *   PLAYWRIGHT_MODULE       module specifier/path for Playwright (default "playwright")
 *   CHROME_PATH             optional explicit Chromium executable
 *   PERF_SLUG               slug for the benchmark article (default perf-<timestamp>)
 *   PERF_REUSE=1            open PERF_SLUG without creating it (public, existing article)
 *   PERF_CHARS              characters to type (default 4000)
 *   PERF_PAGES              extra pages opened for presence (default 4)
 *   PERF_TYPE_DELAY         per-key delay ms for keyboard.type (default 0)
 *   PERF_TYPING_P95_MS      threshold for input->next-frame p95 ms (default 120)
 *   PERF_TYPING_MAX_MS      threshold for worst input->next-frame ms (default 500)
 *   PERF_FRAME_P95_MS       threshold for rAF frame delta p95 ms (default 50)
 *   PERF_MAX_LONG_TASK_MS   threshold for longest longtask ms (default 250)
 *
 * Exit code: 0 when all checks PASS, 1 on any FAIL or runtime error.
 */
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");

const BASE = (process.env.E2E_BASE || "http://127.0.0.1:3000").replace(/\/+$/, "");
const NUM = (name, fallback) => {
  const raw = process.env[name];
  const value = raw === undefined ? NaN : Number(raw);
  return Number.isFinite(value) && value > 0 ? value : fallback;
};

const CHARS = Math.round(NUM("PERF_CHARS", 4000));
const PAGES = Math.round(NUM("PERF_PAGES", 4));
const TYPE_DELAY = Math.max(0, Number(process.env.PERF_TYPE_DELAY || 0) || 0);
const SLUG =
  process.env.PERF_SLUG ||
  `perf-${Date.now().toString(36)}-${Math.floor(Math.random() * 1e4).toString(36)}`;
const REUSE = process.env.PERF_REUSE === "1";
const LIMITS = {
  typingP95Ms: NUM("PERF_TYPING_P95_MS", 120),
  typingMaxMs: NUM("PERF_TYPING_MAX_MS", 500),
  frameP95Ms: NUM("PERF_FRAME_P95_MS", 50),
  maxLongTaskMs: NUM("PERF_MAX_LONG_TASK_MS", 250),
};

const results = [];
const problems = [];

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function check(name, pass, detail = "") {
  results.push({ name, pass: Boolean(pass), detail });
  console.log(`${pass ? "PASS" : "FAIL"}  ${name}${detail ? ` — ${detail}` : ""}`);
}

function percentile(values, p) {
  if (!values.length) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const index = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[index];
}

function attachLogging(page, label) {
  page.on("console", (msg) => {
    if (msg.type() !== "error" && msg.type() !== "warning") return;
    const text = msg.text();
    if (/Failed to load resource: the server responded with a status of 40[14]/.test(text)) return;
    problems.push(`[${label}] console.${msg.type()}: ${text}`);
    console.log(`  ! [${label}] console.${msg.type()}: ${text.slice(0, 240)}`);
  });
  page.on("pageerror", (err) => {
    problems.push(`[${label}] pageerror: ${err.message}`);
    console.log(`  ! [${label}] pageerror: ${err.message}`);
  });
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

async function installPerfHooks(page) {
  await page.evaluate(() => {
    if (window.__perfHooks) return;
    const state = {
      active: false,
      inputLatencies: [],
      frameDeltas: [],
      longTasks: [],
      last: performance.now(),
    };
    const editor = document.querySelector(".ProseMirror");
    editor.addEventListener(
      "input",
      () => {
        if (!state.active) return;
        const t0 = performance.now();
        requestAnimationFrame(() => {
          if (state.active) state.inputLatencies.push(performance.now() - t0);
        });
      },
      true,
    );
    const tick = (now) => {
      if (state.active) state.frameDeltas.push(now - state.last);
      state.last = now;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    try {
      new PerformanceObserver((list) => {
        if (!state.active) return;
        for (const entry of list.getEntries()) state.longTasks.push(entry.duration);
      }).observe({ entryTypes: ["longtask"] });
    } catch {
      // longtask observation is best-effort (unsupported in some builds)
    }
    window.__perfReset = () => {
      state.active = true;
      state.inputLatencies = [];
      state.frameDeltas = [];
      state.longTasks = [];
      state.last = performance.now();
    };
    window.__perfStop = () => {
      state.active = false;
      return {
        inputLatencies: [...state.inputLatencies],
        frameDeltas: [...state.frameDeltas],
        longTasks: [...state.longTasks],
      };
    };
    window.__perfHooks = true;
  });
}

function buildText(total) {
  const unit =
    "The quick brown fox jumps over the lazy dog. 敏捷的棕色狐狸跳过懒狗。实时协作编辑性能基准测试段落，包含中英文与标点。 ";
  let text = "";
  while (text.length < total) text += unit;
  return text.slice(0, total);
}

function parseOnline(title) {
  const match = /在线\s*(\d+)\s*人/.exec(title || "");
  return match ? Number(match[1]) : 0;
}

const browser = await chromium.launch({
  executablePath: process.env.CHROME_PATH || undefined,
  args: ["--no-sandbox"],
});

let context;
const viewers = [];

try {
  context = await browser.newContext({
    viewport: { width: 1440, height: 960 },
    locale: "zh-CN",
  });
  const page = await context.newPage();
  attachLogging(page, "editor");

  console.log(`\n▶ Setup article /${SLUG} (${CHARS} chars, ${PAGES} presence pages)`);
  if (REUSE) {
    await page.goto(`${BASE}/${SLUG}`, { waitUntil: "domcontentloaded" });
  } else {
    await page.goto(`${BASE}/new`, { waitUntil: "domcontentloaded" });
    await page.locator("#new-slug").fill(SLUG);
    await page.getByRole("button", { name: /创建并开始书写/ }).click();
    await page.waitForURL(`**/${SLUG}`, { timeout: 15000 });
  }
  await waitShellReady(page);
  await waitEditable(page, true);

  // -------------------------------------------------------------------------
  console.log("▶ Typing benchmark");
  await page.locator(".ProseMirror").click();
  await page.keyboard.press("Control+End");
  await installPerfHooks(page);
  await page.evaluate(() => window.__perfReset());

  const text = buildText(CHARS);
  const chunkSize = 100;
  for (let i = 0; i < text.length; i += chunkSize) {
    await page.keyboard.type(text.slice(i, i + chunkSize), { delay: TYPE_DELAY });
  }
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
  await sleep(80);
  const raw = await page.evaluate(() => window.__perfStop());

  const typedLength = await page.evaluate(() => {
    const el = document.querySelector(".ProseMirror");
    return el ? (el.textContent || "").replace(/\u200b/g, "").length : 0;
  });
  check(
    "typed characters present in editor",
    typedLength >= CHARS * 0.98,
    `${typedLength}/${CHARS} chars`,
  );

  const typingP95 = percentile(raw.inputLatencies, 95);
  const typingMax = raw.inputLatencies.length ? Math.max(...raw.inputLatencies) : 0;
  const frameP95 = percentile(raw.frameDeltas, 95);
  const frameMax = raw.frameDeltas.length ? Math.max(...raw.frameDeltas) : 0;
  const longTaskMax = raw.longTasks.length ? Math.max(...raw.longTasks) : 0;

  check(
    "input-to-frame p95",
    raw.inputLatencies.length > 0 && typingP95 <= LIMITS.typingP95Ms,
    `${typingP95.toFixed(1)} ms <= ${LIMITS.typingP95Ms} ms (${raw.inputLatencies.length} samples)`,
  );
  check(
    "input-to-frame max",
    typingMax <= LIMITS.typingMaxMs,
    `${typingMax.toFixed(1)} ms <= ${LIMITS.typingMaxMs} ms`,
  );
  check(
    "rAF frame p95",
    raw.frameDeltas.length > 0 && frameP95 <= LIMITS.frameP95Ms,
    `${frameP95.toFixed(1)} ms <= ${LIMITS.frameP95Ms} ms (max ${frameMax.toFixed(1)} ms, ${raw.frameDeltas.length} frames)`,
  );
  check(
    "longest longtask",
    longTaskMax <= LIMITS.maxLongTaskMs,
    `${longTaskMax.toFixed(1)} ms <= ${LIMITS.maxLongTaskMs} ms (${raw.longTasks.length} tasks)`,
  );

  // -------------------------------------------------------------------------
  console.log(`▶ Opening ${PAGES} extra page(s) for presence`);
  for (let i = 0; i < PAGES; i += 1) {
    const viewerContext = await browser.newContext({
      viewport: { width: 1280, height: 800 },
      locale: "zh-CN",
    });
    const viewerPage = await viewerContext.newPage();
    attachLogging(viewerPage, `viewer-${i + 1}`);
    await viewerPage.goto(`${BASE}/${SLUG}`, { waitUntil: "domcontentloaded" });
    await waitShellReady(viewerPage);
    await waitEditable(viewerPage, true);
    viewers.push({ context: viewerContext, page: viewerPage });
  }

  const expectedOnline = 1 + viewers.length;
  let online = 0;
  try {
    await page.waitForFunction(
      (expected) => {
        const title = document.querySelector(".presence-bar")?.getAttribute("title") || "";
        const match = /在线\s*(\d+)\s*人/.exec(title);
        return match && Number(match[1]) >= expected;
      },
      expectedOnline,
      { timeout: 15000 },
    );
  } catch {
    // Report the actual count below instead of throwing.
  }
  online = parseOnline(await page.locator(".presence-bar").getAttribute("title"));
  check(
    "presence shows all connected pages",
    online >= expectedOnline,
    `online ${online} >= ${expectedOnline}`,
  );

  const lastViewer = viewers[viewers.length - 1];
  if (lastViewer) {
    await lastViewer.page.bringToFront();
    await lastViewer.page.locator(".ProseMirror").click();
    await lastViewer.page.keyboard.press("Control+End");
    const typing = lastViewer.page.keyboard.type(" presence-check", { delay: 60 });
    await typing;
    await page.bringToFront();
    let cursors = 0;
    try {
      await page.waitForFunction(() => document.querySelectorAll(".remote-cursor-label").length > 0, {
        timeout: 5000,
      });
    } catch {
      // fall through and report count
    }
    cursors = await page.locator(".remote-cursor-label").count();
    check("remote cursor visible from another page", cursors > 0, `${cursors} label(s)`);
  }

  // -------------------------------------------------------------------------
  await sleep(300);
  check("no browser console/page errors", problems.length === 0, `${problems.length} problem(s)`);
  if (problems.length > 0) {
    for (const problem of problems.slice(0, 8)) console.log(`  - ${problem}`);
  }
} catch (error) {
  check("benchmark completed", false, error?.message || String(error));
} finally {
  await context?.close().catch(() => {});
  for (const viewer of viewers) {
    await viewer.context.close().catch(() => {});
  }
  await browser.close().catch(() => {});
}

const failed = results.filter((item) => !item.pass);
console.log(
  `\n${failed.length === 0 ? "PERF PASS" : "PERF FAIL"} (${results.length - failed.length}/${results.length} checks passed)`,
);
if (failed.length > 0) {
  process.exitCode = 1;
}
