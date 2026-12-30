<script>
  import { untrack } from "svelte";
  import { ArrowRight, Dices, Globe, LockKeyhole, ShieldCheck } from "lucide-svelte";
  import { api } from "../lib/api.js";
  import { slugifyInput, suggestSlug } from "../lib/format.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t } from "../lib/i18n.svelte.js";
  import BareHeader from "./BareHeader.svelte";

  let { navigate, initialSlug = "" } = $props();

  const RESERVED = new Set(["new", "privacy", "admin", "me", "api", "assets", "health", "ws", "robots", "sitemap"]);

  let slug = $state(untrack(() => slugifyInput(initialSlug) || suggestSlug()));
  let visibility = $state("public");
  let pin = $state("");
  let submitting = $state(false);
  let error = $state("");

  const host = typeof window !== "undefined" ? window.location.host : "domain.com";

  $effect(() => {
    document.title = t("新建文档 · Coskrib");
  });

  function validateSlug(value) {
    if (!value) return "";
    if (value.length < 2 || value.length > 48) return t("URL 需要 2–48 个字符");
    if (!/^[a-z0-9][a-z0-9-]*[a-z0-9]$/.test(value)) return t("只能使用小写字母、数字和连字符，且首尾不能是连字符");
    if (value.includes("--")) return t("连字符不能连续出现");
    if (RESERVED.has(value)) return t("这个 URL 被系统保留了，换一个吧");
    return "";
  }

  function refreshSlug() {
    slug = suggestSlug();
    error = "";
  }

  function handleSlugInput(event) {
    slug = slugifyInput(event.currentTarget.value);
    error = "";
  }

  function handlePinInput(event) {
    pin = event.currentTarget.value.replace(/\D/g, "").slice(0, 4);
    error = "";
  }

  async function handleSubmit(event) {
    event.preventDefault();
    if (submitting) return;
    error = "";
    const slugError = validateSlug(slug);
    if (slugError) {
      error = slugError;
      return;
    }
    if (visibility === "private" && !/^\d{4}$/.test(pin)) {
      error = t("私密文档需要设置 4 位数字密码");
      return;
    }
    submitting = true;
    try {
      const result = await api.createArticle({
        slug: slug || undefined,
        visibility,
        pin: visibility === "private" ? pin : undefined,
      });
      navigate(`/${result.article.slug}`);
    } catch (err) {
      if (err?.code === "slug_taken") error = t("这个 URL 已经有人用了，换一个吧");
      else if (err?.code === "reserved_slug") error = t("这个 URL 被系统保留了，换一个吧");
      else if (err?.code === "invalid_slug") error = t("URL 格式不正确：只能使用小写字母、数字和连字符");
      else if (err?.code === "invalid_pin") error = t("私密文档需要 4 位数字密码");
      else error = err?.message || t("创建失败，请稍后重试");
    } finally {
      submitting = false;
    }
  }
</script>

<div class="page-shell">
  <div class="ambient" aria-hidden="true"></div>
  <BareHeader {navigate} />

  <main class="new-page">
    <section class="new-card">
      <p class="kicker">{t("NEW SHEET · 新建共享文档")}</p>
      <h1 class="new-title">{t("开一张新的纸")}</h1>
      <p class="new-sub">{t("创建后你就是 Owner，可以设置公开或私密、锁定编辑、删除文档。")}</p>

      <form class="new-form" onsubmit={handleSubmit} novalidate>
        <div class="field">
          <label class="field-label" for="new-slug">{t("文稿地址")}</label>
          <div class="slug-field">
            <span class="slug-prefix">{host}/</span>
            <input
              id="new-slug"
              class="slug-input"
              type="text"
              value={slug}
              oninput={handleSlugInput}
              placeholder={t("留空则随机生成")}
              maxlength="48"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false"
            />
            <button class="icon-btn slug-dice" type="button" onclick={refreshSlug} title={t("随机换一个地址")} aria-label={t("随机换一个地址")}>
              <Dices size={17} strokeWidth={1.9} />
            </button>
          </div>
          <p class="field-hint">{t("用小写字母、数字和连字符；也可以直接访问")} <code>https://{host}/newarticle</code> {t("这样的地址来创建。")}</p>
        </div>

        <div class="field">
          <span class="field-label">{t("谁可以进入")}</span>
          <div class="choice-grid" role="radiogroup" aria-label={t("可见性")}>
            <button
              type="button"
              class={["choice-card", { active: visibility === "public" }]}
              role="radio"
              aria-checked={visibility === "public"}
              onclick={() => { visibility = "public"; error = ""; }}
            >
              <span class="choice-icon"><Globe size={19} strokeWidth={1.9} /></span>
              <span class="choice-copy">
                <span class="choice-title">{t("公开")}</span>
                <span class="choice-desc">{t("拿到链接的人就能查看，未锁定时可直接参与编辑。")}</span>
              </span>
            </button>
            <button
              type="button"
              class={["choice-card", { active: visibility === "private" }]}
              role="radio"
              aria-checked={visibility === "private"}
              onclick={() => { visibility = "private"; error = ""; }}
            >
              <span class="choice-icon"><LockKeyhole size={19} strokeWidth={1.9} /></span>
              <span class="choice-copy">
                <span class="choice-title">{t("私密")}</span>
                <span class="choice-desc">{t("需要 4 位数字密码才能进入，不会被搜索引擎收录。")}</span>
              </span>
            </button>
          </div>
        </div>

        {#if visibility === "private"}
          <div class="field pin-field">
            <label class="field-label" for="new-pin">{t("4 位进入密码")}</label>
            <input
              id="new-pin"
              class="pin-input"
              type="text"
              inputmode="numeric"
              value={pin}
              oninput={handlePinInput}
              placeholder="••••"
              maxlength="4"
              autocomplete="off"
            />
            <p class="field-hint">{t("只支持 4 位数字；之后可以在文章设置里修改密码或转为公开。")}</p>
          </div>
        {/if}

        {#if error}
          <p class="form-error" role="alert">{error}</p>
        {/if}

        <div class="new-actions">
          <button class="btn btn-ink btn-lg" type="submit" disabled={submitting}>
            {#if submitting}
              <span class="spinner" aria-hidden="true"></span> {t("正在创建…")}
            {:else}
              <ShieldCheck size={18} strokeWidth={2} /> {t("创建并开始书写")} <ArrowRight size={17} strokeWidth={2} />
            {/if}
          </button>
          <button class="btn btn-ghost btn-lg" type="button" onclick={() => navigate("/main")}>{t("取消")}</button>
        </div>
      </form>
    </section>
    <p class="new-footnote">
      {t("创建即成为 Owner · 文档内容实时同步给所有在线成员 ·")}
      <span class="app-version">{APP_VERSION_LABEL}</span> ·
      <a class="version-link" href="/privacy" onclick={(event) => { event.preventDefault(); navigate("/privacy"); }}>{t("隐私说明")}</a>
    </p>
  </main>
</div>
