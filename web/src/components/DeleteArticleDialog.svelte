<script>
  import { Trash2, TriangleAlert, X } from "lucide-svelte";
  import { Dialog } from "bits-ui";
  import { api } from "../lib/api.js";
  import { t } from "../lib/i18n.svelte.js";

  let { open = false, slug, onClose, onDeleted } = $props();

  let confirm = $state("");
  let busy = $state(false);
  let error = $state("");

  $effect(() => {
    if (open) {
      confirm = "";
      busy = false;
      error = "";
    }
  });

  const matches = $derived(confirm.trim() === slug);

  async function handleDelete(event) {
    event?.preventDefault();
    if (!matches || busy) return;
    busy = true;
    error = "";
    try {
      await api.deleteArticle(slug, confirm.trim());
      onDeleted?.();
    } catch (err) {
      error = err?.message || t("删除失败，请稍后重试");
      busy = false;
    }
  }
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next && !busy) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card modal-sm">
      <div class="modal-scroll">
      <div class="modal-head">
        <div>
          <Dialog.Title class="modal-title danger-title"><TriangleAlert size={18} strokeWidth={2.1} /> {t("删除这篇文章？")}</Dialog.Title>
          <Dialog.Description class="modal-desc">
            <strong>/{slug}</strong> {t("的全部内容、图片和访问权限都会被永久删除，无法恢复。")}
          </Dialog.Description>
        </div>
        <Dialog.Close class="icon-btn" aria-label={t("关闭")} disabled={busy}>
          <X size={17} strokeWidth={2} />
        </Dialog.Close>
      </div>
      <form class="modal-form" onsubmit={handleDelete}>
        <label class="field-label" for="delete-confirm">{t("输入")} <code class="inline-code">{slug}</code> {t("确认删除")}</label>
        <input
          id="delete-confirm"
          class="text-input"
          type="text"
          value={confirm}
          oninput={(event) => { confirm = event.currentTarget.value; error = ""; }}
          placeholder={slug}
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          disabled={busy}
        />
        {#if error}
          <p class="form-error" role="alert">{error}</p>
        {/if}
        <div class="modal-actions">
          <span></span>
          <div class="modal-actions-right">
            <button class="btn btn-ghost" type="button" onclick={() => onClose?.()} disabled={busy}>{t("取消")}</button>
            <button class="btn btn-danger" type="submit" disabled={!matches || busy}>
              {#if busy}
                <span class="spinner" aria-hidden="true"></span> {t("正在删除…")}
              {:else}
                <Trash2 size={15} strokeWidth={2} /> {t("永久删除")}
              {/if}
            </button>
          </div>
        </div>
      </form>
      </div>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
