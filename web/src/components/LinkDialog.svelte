<script>
  import { Link2, Unlink, X } from "lucide-svelte";
  import { Dialog } from "bits-ui";
  import { normalizeLinkUrl } from "../lib/format.js";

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
      error = "请输入有效的链接，例如 https://example.com 或 mailto:hi@example.com";
      return;
    }
    onSubmit?.(normalized);
  }

  const hint = $derived(
    hasSelection
      ? "链接会应用到选中的文字。"
      : active
        ? "当前光标位于这个链接中，应用后会更新整段链接地址。"
        : "当前没有选中文字，链接会直接插入到光标位置。",
  );
</script>

<Dialog.Root {open} onOpenChange={(next) => { if (!next) onClose?.(); }}>
  <Dialog.Portal>
    <Dialog.Overlay class="modal-overlay" />
    <Dialog.Content class="modal-card modal-sm">
      <div class="modal-head">
        <div>
          <Dialog.Title class="modal-title">插入链接</Dialog.Title>
          <Dialog.Description class="modal-desc">{hint}</Dialog.Description>
        </div>
        <Dialog.Close class="icon-btn" aria-label="关闭">
          <X size={17} strokeWidth={2} />
        </Dialog.Close>
      </div>
      <form class="modal-form" onsubmit={handleSubmit}>
        <label class="field-label" for="link-url">链接地址</label>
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
              <Unlink size={15} strokeWidth={2} /> 移除链接
            </button>
          {:else}
            <span></span>
          {/if}
          <div class="modal-actions-right">
            <button class="btn btn-ghost" type="button" onclick={() => onClose?.()}>取消</button>
            <button class="btn btn-ink" type="submit">{active ? "更新链接" : "插入链接"}</button>
          </div>
        </div>
      </form>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
