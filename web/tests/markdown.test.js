import { describe, expect, test } from "bun:test";
import { schema } from "../src/lib/editor/schema.js";
import { serializeMarkdown, serializeText } from "../src/lib/editor/markdown.js";

const { doc, paragraph, heading, blockquote, code_block, image, hard_break } = schema.nodes;
const { strong, em, underline, strike, spoiler, code, link } = schema.marks;

function text(value, marks = []) {
  return schema.text(value, marks);
}

function p(...children) {
  return paragraph.create(null, children);
}

function docWith(...blocks) {
  return doc.create(null, blocks);
}

describe("serializeMarkdown", () => {
  test("serializes Telegram-style inline marks", () => {
    const d = docWith(
      p(
        text("bold", [strong.create()]),
        text(" "),
        text("italic", [em.create()]),
        text(" "),
        text("both", [strong.create(), em.create()]),
        text(" "),
        text("under", [underline.create()]),
        text(" "),
        text("gone", [strike.create()]),
        text(" "),
        text("secret", [spoiler.create()]),
        text(" "),
        text("code()", [code.create()]),
      ),
    );
    expect(serializeMarkdown(d)).toBe(
      "**bold** *italic* ***both*** __under__ ~~gone~~ ||secret|| `code()`",
    );
  });

  test("keeps whitespace outside delimiters", () => {
    const d = docWith(p(text("Hello ", [strong.create()]), text("brave ", [em.create()]), text("world")));
    expect(serializeMarkdown(d)).toBe("**Hello** *brave* world");
  });

  test("escapes literal Markdown syntax", () => {
    const d = docWith(p(text("# not a heading **x** _x_ ||y|| [z](https://e.x) > quote `tick`")));
    expect(serializeMarkdown(d)).toBe(
      "\\# not a heading \\*\\*x\\*\\* \\_x\\_ \\|\\|y\\|\\| \\[z\\](https://e.x) \\> quote \\`tick\\`",
    );
  });

  test("serializes headings with levels and inline marks", () => {
    const d = docWith(
      heading.create({ level: 1 }, [text("标题 "), text("重点", [strong.create()])]),
      heading.create({ level: 2 }, []),
      p(text("正文")),
      heading.create({ level: 3 }, [text("三级")]),
    );
    expect(serializeMarkdown(d)).toBe("# 标题 **重点**\n\n## \n\n正文\n\n### 三级");
  });

  test("groups adjacent runs with identical marks and serializes links", () => {
    const d = docWith(
      p(
        text("go ", []),
        text("now", [strong.create(), link.create({ href: "https://example.com/a" })]),
        text("here", [link.create({ href: "https://example.com/b(c)" })]),
      ),
    );
    expect(serializeMarkdown(d)).toBe(
      "go [**now**](https://example.com/a)[here](https://example.com/b%28c%29)",
    );
  });

  test("links wrapping code are supported", () => {
    const d = docWith(
      p(text("run", [code.create(), link.create({ href: "https://example.com" })])),
    );
    expect(serializeMarkdown(d)).toBe("[`run`](https://example.com)");
  });

  test("serializes paragraphs, hard breaks, quotes and code blocks", () => {
    const d = docWith(
      p(text("line one"), hard_break.create(), text("line two")),
      blockquote.create(null, [p(text("quoted")), p(text("second ", [em.create()]), text("part", [em.create()]))]),
      code_block.create({ lang: "rust" }, [text("let x = 1;")]),
      code_block.create({ lang: "" }, [text("has ``` fence inside")]),
    );
    expect(serializeMarkdown(d)).toBe(
      [
        "line one\nline two",
        "> quoted\n\n> *second part*",
        "```rust\nlet x = 1;\n```",
        "````\nhas ``` fence inside\n````",
      ].join("\n\n"),
    );
  });

  test("serializes attachment images and drops foreign image sources", () => {
    const goodImage = image.create({
      src: "/api/articles/demo/attachments/abc123def4567890",
      alt: "My [photo]",
      attachmentId: "abc123def4567890",
      width: 800,
      height: 600,
    });
    const badImage = image.create({
      src: "https://evil.example/pixel.png",
      alt: "tracker",
      attachmentId: "",
      width: 1,
      height: 1,
    });
    const d = docWith(p(text("Look "), goodImage, text(" "), badImage));
    expect(serializeMarkdown(d)).toBe(
      "Look ![My \\[photo\\]](/api/articles/demo/attachments/abc123def4567890) ",
    );
  });

  test("serializes horizontal rules", () => {
    const d = docWith(p(text("above")), schema.nodes.horizontal_rule.create(), p(text("below")));
    expect(serializeMarkdown(d)).toBe("above\n\n----\n\nbelow");
  });

  test("empty document serializes to an empty string", () => {
    expect(serializeMarkdown(docWith(p()))).toBe("");
  });
});

describe("serializeText", () => {
  test("extracts plain text with block separators, breaks and image placeholders", () => {
    const d = docWith(
      p(text("Hello ", [strong.create()]), text("world")),
      p(text("line"), hard_break.create(), text("break")),
      blockquote.create(null, [p(text("quoted"))]),
      p(
        text("pic "),
        image.create({
          src: "/api/articles/demo/attachments/abc123def4567890",
          alt: "Sunset",
          attachmentId: "abc123def4567890",
          width: 10,
          height: 10,
        }),
      ),
    );
    expect(serializeText(d)).toBe("Hello world\n\nline\nbreak\n\nquoted\n\npic [图片：Sunset]");
  });
});
