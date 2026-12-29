<script>
  let { headings = [], activeIndex = 0, onSelect } = $props();
</script>

<aside class="outline-aside" aria-label="文档大纲">
  <div class="outline-card">
    <div class="outline-head">
      <span class="kicker">Outline</span>
      <span class="outline-title">大纲</span>
      <span class="outline-count">{headings.length}</span>
    </div>
    <nav class="outline-list" aria-label="标题导航">
      {#each headings as heading, index (index)}
        <button
          type="button"
          class={[
            "outline-item",
            `outline-level-${heading.level}`,
            { active: index === activeIndex },
          ]}
          aria-current={index === activeIndex ? "location" : undefined}
          title={heading.text}
          onclick={() => onSelect?.(index)}
        >
          <span class="outline-marker" aria-hidden="true"></span>
          <span class="outline-text">{heading.text}</span>
        </button>
      {/each}
    </nav>
  </div>
</aside>
