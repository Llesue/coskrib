<script>
  import { onMount, onDestroy } from "svelte";
  import { ArrowLeft, ArrowRight, KeyRound, LockKeyhole } from "lucide-svelte";
  import { api, ApiError } from "../lib/api.js";
  import { APP_VERSION_LABEL } from "../lib/version.js";
  import { t } from "../lib/i18n.svelte.js";
  import BareHeader from "./BareHeader.svelte";

  let { slug, navigate, onUnlocked } = $props();

  let pin = $state("");
  let error = $state("");
  let submitting = $state(false);
  let shake = $state(false);
  let cooldown = $state(0);
  let timer = null;

  $effect(() => {
    document.title = t("私密文档 · Coskrib");
  });

  onMount(() => {
    requestAnimationFrame(() => document.getElementById("gate-pin")?.focus());
  });
  onDestroy(() => {
    if (timer) clearInterval(timer);
  });

  function startCooldown(seconds) {
    if (!seconds || seconds <= 0) return;
    cooldown = Math.ceil(seconds);
    if (timer) clearInterval(timer);
    timer = setInterval(() => {
      cooldown = Math.max(0, cooldown - 1);
      if (cooldown === 0) {
        if (timer) clearInterval(timer);
        timer = null;
        error = "";
      }
    }, 1000);
  }

  function triggerShake() {
    shake = false;
    requestAnimationFrame(() => {
      shake = true;
      setTimeout(() => (shake = false), 450);
    });
  }

  function handleInput(event) {
    pin = event.currentTarget.value.replace(/\D/g, "").slice(0, 4);
    if (error && cooldown === 0) error = "";
  }

  async function handleSubmit(event) {
    event?.preventDefault();
    if (submitting || cooldown > 0) return;
    if (!/^\d{4}$/.test(pin)) {
      error = t("请输入 4 位数字密码");
      triggerShake();
      return;
    }
    submitting = true;
    error = "";
    try {
      await api.unlockArticle(slug, pin);
      onUnlocked();
    } catch (err) {
      if (err instanceof ApiError) {
        if (err.code === "too_many_attempts") {
          error = t("尝试次数过多，请稍后再试");
          startCooldown(err.retryAfterSecs || 60);
        } else if (err.code === "invalid_pin") {
          error = t("密码不对，再试一次");
          pin = "";
          triggerShake();
          requestAnimationFrame(() => document.getElementById("gate-pin")?.focus());
        } else if (err.code === "invalid_pin_format") {
          error = t("密码必须是 4 位数字");
          triggerShake();
        } else if (err.code === "network_error") {
          error = err.message;
        } else {
          error = err.message || t("验证失败，请稍后再试");
        }
      } else {
        error = t("验证失败，请稍后再试");
      }
    } finally {
      submitting = false;
    }
  }
</script>

<div class="page-shell">
  <div class="ambient" aria-hidden="true"></div>
  <BareHeader {navigate} />

  <main class="center-page">
    <section class="gate-card">
      <div class="gate-seal" aria-hidden="true">
        <LockKeyhole size={26} strokeWidth={1.8} />
      </div>
      <p class="kicker">{t("PRIVATE SHEET · 私密文档")}</p>
      <h1 class="gate-title">/{slug}</h1>
      <p class="gate-copy">{t("这是一张上锁的纸。输入 4 位密码，进入后即可一起实时编辑。")}</p>

      <form class="gate-form" onsubmit={handleSubmit}>
        <label class="sr-only" for="gate-pin">{t("4 位密码")}</label>
        <div class={["pin-box", { shake, "has-error": !!error }]}>
          <KeyRound size={18} strokeWidth={1.9} aria-hidden="true" />
          <input
            id="gate-pin"
            type="text"
            inputmode="numeric"
            pattern="[0-9]*"
            maxlength="4"
            autocomplete="off"
            value={pin}
            oninput={handleInput}
            placeholder="••••"
            disabled={submitting || cooldown > 0}
            aria-invalid={!!error}
            aria-describedby="gate-error"
          />
        </div>
        <div class="gate-error-row" id="gate-error" role="alert" aria-live="assertive">
          {#if error}{error}{:else if cooldown > 0}{t("请在 {cooldown} 秒后重试", { cooldown })}{:else}&nbsp;{/if}
        </div>
        <button class="btn btn-ink btn-lg gate-submit" type="submit" disabled={submitting || cooldown > 0 || pin.length !== 4}>
          {#if submitting}
            <span class="spinner" aria-hidden="true"></span> {t("正在验证…")}
          {:else if cooldown > 0}
            {t("请等待 {cooldown} 秒", { cooldown })}
          {:else}
            {t("进入文档")} <ArrowRight size={17} strokeWidth={2} />
          {/if}
        </button>
      </form>

      <div class="gate-footer">
        <button class="text-link" type="button" onclick={() => navigate("/main")}>
          <ArrowLeft size={14} strokeWidth={2} /> {t("回到 /main")}
        </button>
        <span class="gate-hint">{t("私密文档不会被搜索引擎收录")}</span>
      </div>
      <p class="card-version">
        Coskrib · {APP_VERSION_LABEL} ·
        <a class="version-link" href="/privacy" onclick={(event) => { event.preventDefault(); navigate("/privacy"); }}>{t("隐私说明")}</a>
      </p>
    </section>
  </main>
</div>
