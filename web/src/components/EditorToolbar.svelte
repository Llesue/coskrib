<script>
  import {
    Bold,
    ImagePlus,
    Italic,
    Link2,
    LoaderCircle,
    Redo2,
    Strikethrough,
    Underline,
    Undo2,
  } from "lucide-svelte";
  import PresenceBar from "./PresenceBar.svelte";
  import { t } from "../lib/i18n.svelte.js";

  let {
    toolbar,
    disabled = false,
    uploading = false,
    users = [],
    online = 0,
    editable = false,
    onUndo,
    onRedo,
    onFormat,
    onLink,
    onImage,
  } = $props();
</script>

{#snippet iconUndo()}<Undo2 size={16} strokeWidth={2} />{/snippet}
{#snippet iconRedo()}<Redo2 size={16} strokeWidth={2} />{/snippet}
{#snippet iconBold()}<Bold size={16} strokeWidth={2.4} />{/snippet}
{#snippet iconItalic()}<Italic size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconUnderline()}<Underline size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconStrike()}<Strikethrough size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconLink()}<Link2 size={16} strokeWidth={2} />{/snippet}
{#snippet iconImage()}<ImagePlus size={16} strokeWidth={2} />{/snippet}

{#snippet tool({ label, tip, active = false, unavailable = false, action, icon })}
  <button
    type="button"
    class={["tool-btn", { active }]}
    aria-label={label}
    aria-pressed={active}
    title={tip}
    disabled={disabled || unavailable}
    onclick={(event) => {
      event.preventDefault();
      action?.();
    }}
  >
    {@render icon()}
  </button>
{/snippet}

<div class="editor-toolbar" role="toolbar" aria-label={t("格式工具栏")}>
  <div class="toolbar-scroll">
    {@render tool({ label: t("撤销"), tip: t("撤销 (Ctrl/⌘+Z)"), unavailable: !toolbar.canUndo, action: onUndo, icon: iconUndo })}
    {@render tool({ label: t("重做"), tip: t("重做 (Ctrl/⌘+Shift+Z)"), unavailable: !toolbar.canRedo, action: onRedo, icon: iconRedo })}
    <span class="tool-sep" aria-hidden="true"></span>
    {@render tool({ label: t("加粗"), tip: t("加粗 (Ctrl/⌘+B) · 或输入 **文字**"), active: toolbar.marks.strong, action: () => onFormat("strong"), icon: iconBold })}
    {@render tool({ label: t("斜体"), tip: t("斜体 (Ctrl/⌘+I) · 或输入 *文字*"), active: toolbar.marks.em, action: () => onFormat("em"), icon: iconItalic })}
    {@render tool({ label: t("下划线"), tip: t("下划线 (Ctrl/⌘+U) · 或输入 __文字__"), active: toolbar.marks.underline, action: () => onFormat("underline"), icon: iconUnderline })}
    {@render tool({ label: t("删除线"), tip: t("删除线 (Ctrl/⌘+Shift+X) · 或输入 ~~文字~~"), active: toolbar.marks.strike, action: () => onFormat("strike"), icon: iconStrike })}
    <span class="tool-sep" aria-hidden="true"></span>
    {@render tool({ label: t("链接"), tip: t("插入或编辑链接 (Ctrl/⌘+K) · 或输入 [文字](网址)"), active: toolbar.marks.link || !!toolbar.linkHref, action: onLink, icon: iconLink })}
  </div>
  <button
    type="button"
    class="tool-btn tool-image"
    aria-label={t("插入图片")}
    title={t("插入图片（也可以右键编辑器，或直接粘贴 / 拖入图片）")}
    disabled={disabled || uploading}
    onclick={(event) => {
      event.preventDefault();
      onImage?.();
    }}
  >
    {#if uploading}
      <LoaderCircle class="spin" size={16} strokeWidth={2.1} />
    {:else}
      {@render iconImage()}
    {/if}
  </button>
  <div class="toolbar-presence">
    <PresenceBar {users} {online} {editable} />
  </div>
</div>
