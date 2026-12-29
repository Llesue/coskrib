<script>
  import {
    Bold,
    Code,
    EyeOff,
    Heading1,
    Heading2,
    Heading3,
    ImagePlus,
    Italic,
    Link2,
    LoaderCircle,
    Redo2,
    SquareCode,
    Strikethrough,
    TextQuote,
    Underline,
    Undo2,
  } from "lucide-svelte";
  import PresenceBar from "./PresenceBar.svelte";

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
    onBlock,
    onLink,
    onImage,
  } = $props();
</script>

{#snippet iconHeading1()}<Heading1 size={17} strokeWidth={2} />{/snippet}
{#snippet iconHeading2()}<Heading2 size={17} strokeWidth={2} />{/snippet}
{#snippet iconHeading3()}<Heading3 size={17} strokeWidth={2} />{/snippet}
{#snippet iconUndo()}<Undo2 size={16} strokeWidth={2} />{/snippet}
{#snippet iconRedo()}<Redo2 size={16} strokeWidth={2} />{/snippet}
{#snippet iconBold()}<Bold size={16} strokeWidth={2.4} />{/snippet}
{#snippet iconItalic()}<Italic size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconUnderline()}<Underline size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconStrike()}<Strikethrough size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconSpoiler()}<EyeOff size={16} strokeWidth={2} />{/snippet}
{#snippet iconCode()}<Code size={16} strokeWidth={2.1} />{/snippet}
{#snippet iconCodeBlock()}<SquareCode size={16} strokeWidth={2} />{/snippet}
{#snippet iconQuote()}<TextQuote size={16} strokeWidth={2} />{/snippet}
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

<div class="editor-toolbar" role="toolbar" aria-label="格式工具栏">
  <div class="toolbar-scroll">
    {@render tool({ label: "撤销", tip: "撤销 (Ctrl/⌘+Z)", unavailable: !toolbar.canUndo, action: onUndo, icon: iconUndo })}
    {@render tool({ label: "重做", tip: "重做 (Ctrl/⌘+Shift+Z)", unavailable: !toolbar.canRedo, action: onRedo, icon: iconRedo })}
    <span class="tool-sep" aria-hidden="true"></span>
    {@render tool({ label: "加粗", tip: "加粗 (Ctrl/⌘+B) · 或输入 **文字**", active: toolbar.marks.strong, action: () => onFormat("strong"), icon: iconBold })}
    {@render tool({ label: "斜体", tip: "斜体 (Ctrl/⌘+I) · 或输入 *文字*", active: toolbar.marks.em, action: () => onFormat("em"), icon: iconItalic })}
    {@render tool({ label: "下划线", tip: "下划线 (Ctrl/⌘+U) · 或输入 __文字__", active: toolbar.marks.underline, action: () => onFormat("underline"), icon: iconUnderline })}
    {@render tool({ label: "删除线", tip: "删除线 (Ctrl/⌘+Shift+X) · 或输入 ~~文字~~", active: toolbar.marks.strike, action: () => onFormat("strike"), icon: iconStrike })}
    {@render tool({ label: "剧透", tip: "剧透 (Ctrl/⌘+Shift+P) · 或输入 ||文字||", active: toolbar.marks.spoiler, action: () => onFormat("spoiler"), icon: iconSpoiler })}
    {@render tool({ label: "行内代码", tip: "行内代码 (Ctrl/⌘+E) · 或输入 `代码`", active: toolbar.marks.code, action: () => onFormat("code"), icon: iconCode })}
    {@render tool({ label: "代码块", tip: "代码块 (Ctrl/⌘+Alt+C) · 或输入 ```语言 + 空格", active: toolbar.block === "code_block", action: () => onBlock("code_block"), icon: iconCodeBlock })}
    {@render tool({ label: "引用", tip: "引用 (Ctrl/⌘+Shift+9) · 或输入 > + 空格", active: toolbar.block === "blockquote", action: () => onBlock("blockquote"), icon: iconQuote })}
    <span class="tool-sep" aria-hidden="true"></span>
    {@render tool({ label: "标题 1", tip: "一级标题 (Ctrl/⌘+Alt+1) · 或输入 # + 空格", active: toolbar.block === "heading1", action: () => onBlock("heading1"), icon: iconHeading1 })}
    {@render tool({ label: "标题 2", tip: "二级标题 (Ctrl/⌘+Alt+2) · 或输入 ## + 空格", active: toolbar.block === "heading2", action: () => onBlock("heading2"), icon: iconHeading2 })}
    {@render tool({ label: "标题 3", tip: "三级标题 (Ctrl/⌘+Alt+3) · 或输入 ### + 空格", active: toolbar.block === "heading3", action: () => onBlock("heading3"), icon: iconHeading3 })}
    <span class="tool-sep" aria-hidden="true"></span>
    {@render tool({ label: "链接", tip: "插入或编辑链接 (Ctrl/⌘+K) · 或输入 [文字](网址)", active: toolbar.marks.link || !!toolbar.linkHref, action: onLink, icon: iconLink })}
  </div>
  <button
    type="button"
    class="tool-btn tool-image"
    aria-label="插入图片"
    title="插入图片（也可以右键编辑器，或直接粘贴 / 拖入图片）"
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
