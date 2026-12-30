<script>
  import { ExternalLink, Link2, Unlink, X } from "lucide-svelte";
  import { Dialog } from "bits-ui";
  import { normalizeLinkUrl } from "../lib/format.js";
  import { t } from "../lib/i18n.svelte.js";

  let {
    open = false,
    href = "",
    active = false,
    hasSelection = false,
    onClose,
    onSubmit,
    onRemove,
  } = $props();

  let value = $state("");
  let error = $state("");
  let inputEl = $state(null);

  $effect(() => {
    if (open) {
      value = href || "";
      error = "";
      queueMicrotask(() => inputEl?.focus());
    }
  });

  function handleSubmit(event) {
    event.preventDefault();
    const normalized = normalizeLinkUrl(value);
    if (!normalized) {
      error = t("请输入有效的链接，例如 https://example.com 或 mailto:hi@example.com");
      return;
    }
    onSubmit?.(normalized);
  }

  function openLink() {
    const normalized = normalizeLinkUrl(value);
    if (!normalized) {
      error = t("请输入有效的链接，例如 https://example.com 或 mailto:hi@example.com");
      return;
    }
    if (normalized.startsWith("mailto:")) {
      window.location.href = normalized;
      return;
    }
    const anchor = document.createElement("a");
    anchor.href = normalized;
    anchor.target = "_blank";
    anchor.rel = "noopener noreferrer";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
  }

  const hint = $derived(
    hasSelection
      ? t("链接会应用到选中的文字。")
      : active
        ? t("当前光标位于这个链接中，应用后会更新整段链接地址。")
        : t("当前没有选中文字，链接会直接插入到光标位置。"),
  );
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card modal-sm">
      <div class="modal-scroll">
      <div class="modal-head">
        <div>
          <Dialog.Title class="modal-title">{t("插入链接")}</Dialog.Title>
          <Dialog.Description class="modal-desc">{hint}</Dialog.Description>
        </div>
        <Dialog.Close class="icon-btn" aria-label={t("关闭")}>
          <X size={17} strokeWidth={2} />
        </Dialog.Close>
      </div>
      <form class="modal-form" onsubmit={handleSubmit}>
        <label class="field-label" for="link-url">{t("链接地址")}</label>
        <div class={["input-with-icon", { "has-error": !!error }]}>
          <Link2 size={16} strokeWidth={2} aria-hidden="true" />
          <input
            id="link-url"
            bind:this={inputEl}
            type="text"
            value={value}
            oninput={(event) => { value = event.currentTarget.value; error = ""; }}
            placeholder="https://example.com"
            autocomplete="off"
            spellcheck="false"
          />
        </div>
        {#if error}
          <p class="form-error" role="alert">{error}</p>
        {/if}
        <div class="modal-actions">
          {#if active}
            <button class="btn btn-danger-ghost" type="button" onclick={() => onRemove?.()}>
              <Unlink size={15} strokeWidth={2} /> {t("移除链接")}
            </button>
          {:else}
            <span></span>
          {/if}
          <div class="modal-actions-right">
            {#if active}
              <button class="btn btn-ghost" type="button" onclick={openLink}>
                <ExternalLink size={15} strokeWidth={2} /> {t("打开链接")}
              </button>
            {/if}
            <button class="btn btn-ghost" type="button" onclick={() => onClose?.()}>{t("取消")}</button>
            <button class="btn btn-ink" type="submit">{active ? t("更新链接") : t("插入链接")}</button>
          </div>
        </div>
      </form>
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
