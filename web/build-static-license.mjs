import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

function escapeHtml(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

function renderBlock(block) {
  return `<p lang="en">${escapeHtml(block.replace(/\r?\n/g, " "))}</p>`;
}

const output = process.argv[2];
const license = readFileSync(new URL("../LICENSE", import.meta.url), "utf8");
const [title, ...blocks] = license.trim().split(/\r?\n[ \t]*\r?\n/);
const sections = blocks.map((block) => `    ${renderBlock(block.trim())}`).join("\n");

writeFileSync(join(output, "license.html"), `<!doctype html>
<html lang="ja">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title data-en="${escapeHtml(title)} — golver">MITライセンス — golver</title>
  <link rel="stylesheet" href="./style.css">
  <script type="module" src="./v2/i18n.js"></script>
</head>
<body>
  <header class="site-header">
    <div class="site-bar">
      <div class="brand"><strong>golver</strong></div>
      <nav class="site-nav" aria-label="案内" data-en-label="Navigation">
        <a class="spec-link" href="./solver/" data-en="Back to solver">ソルバに戻る</a>
        <button type="button" id="language">English</button>
      </nav>
    </div>
  </header>
  <main class="reference-page license-page">
    <h1 data-en="${escapeHtml(title)}">MITライセンス</h1>
${sections}
    <p><a href="./third-party-licenses.html" data-en="Third-party licenses">第三者ライセンス</a></p>
  </main>
</body>
</html>
`);
