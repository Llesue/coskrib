<script>
  import { Copy } from "lucide-svelte";
  import { copyText, slugifyHeading } from "../lib/format.js";
  import { toast } from "../lib/toast.svelte.js";
  import { t } from "../lib/i18n.svelte.js";

  let { headings = [], activeIndex = 0, onSelect, slug = "" } = $props();

  const items = $derived.by(() => {
    const counts = new Map();
    return headings.map((heading, index) => {
      const base = slugifyHeading(heading.text);
      const count = (counts.get(base) || 0) + 1;
      counts.set(base, count);
      return {
        ...heading,
        index,
        id: count === 1 ? base : `${base}-${count}`,
      };
    });
  });

  async function copyAnchor(event, id) {
    event.preventDefault();
    event.stopPropagation();
    const origin = typeof window !== "undefined" ? window.location.origin : "";
    const url = `${origin}/${slug}#${id}`;
    const ok = await copyText(url);
    if (ok) toast.success(t("已复制标题链接"));
    else toast.error(t("复制失败，请手动复制地址"));
  }
</script>

<aside class="outline-aside" aria-label={t("文档大纲")}>
  <div class="outline-card">
    <div class="outline-head">
      <span class="kicker">Outline</span>
      <span class="outline-title">{t("大纲")}</span>
      <span class="outline-count">{headings.length}</span>
    </div>
    <nav class="outline-list" aria-label={t("标题导航")}>
      {#each items as heading (heading.index)}
        <div class="outline-row">
          <button
            type="button"
            class={[
              "outline-item",
              `outline-level-${heading.level}`,
              { active: heading.index === activeIndex },
            ]}
            aria-current={heading.index === activeIndex ? "location" : undefined}
            title={heading.text}
            onclick={() => onSelect?.(heading.index)}
          >
            <span class="outline-marker" aria-hidden="true"></span>
            <span class="outline-text">{heading.text}</span>
          </button>
          <button
            type="button"
            class="outline-copy"
            aria-label={t("复制“{title}”的链接", { title: heading.text })}
            title={t("复制标题链接")}
            onclick={(event) => copyAnchor(event, heading.id)}
          >
            <Copy size={12} strokeWidth={2} />
          </button>
        </div>
      {/each}
    </nav>
  </div>
</aside>
