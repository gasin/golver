import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

function escapeHtml(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

function renderBlock(block) {
  if (/^\d+\. .+$/.test(block)) {
    return `<h2>${escapeHtml(block)}</h2>`;
  }
  const credit = block.match(/^(.+ )golver\r?\n[ \t]*(https:\/\/\S+)$/);
  if (credit) {
    const [, label, url] = credit;
    return `<p class="license-credit">${escapeHtml(label)}<a href="${escapeHtml(url)}">golver</a></p>`;
  }
  return `<p>${escapeHtml(block.replace(/\r?\n/g, " "))}</p>`;
}

const output = process.argv[2];
const license = readFileSync(new URL("../LICENSE", import.meta.url), "utf8");
const [title, ...blocks] = license.trim().split(/\r?\n[ \t]*\r?\n/);
const sections = blocks.map((block) => `    ${renderBlock(block.trim())}`).join("\n");

writeFileSync(join(output, "license.html"), `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(title)}</title>
  <link rel="stylesheet" href="./style.css">
  <script type="module" src="./i18n.js"></script>
</head>
<body>
  <header class="site-header">
    <div class="site-bar">
      <div class="brand"><strong>golver</strong></div>
      <a class="spec-link" href="./" data-en="Back to solver">ソルバに戻る</a>
    </div>
  </header>
  <main class="reference-page license-page">
    <h1>${escapeHtml(title)}</h1>
${sections}
  </main>
</body>
</html>
`);
