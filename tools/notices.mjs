// The licences of everything that is inside a release, for its LICENSE file: THIRD-PARTY.md, the text of the
// Apache License, and the notices of the Rust libraries in the programs.
//   node tools/notices.mjs [file]     adds them to the file, or prints them (Markdown); fails when a library has none
import { execFileSync } from "node:child_process";
import { appendFileSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";

const target = "x86_64-pc-windows-msvc";
const cargo = (...args) => execFileSync("cargo", args, { encoding: "utf8", maxBuffer: 1 << 28 });
const all = JSON.parse(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", target)).packages;
// what is really linked: no build tools, no macros
const tree = cargo("tree", "-e", "normal,no-proc-macro", "--target", target, "--prefix", "none", "--locked", "-f", "{p}");
const linked = [...new Set(tree.split(/\r?\n/).map((l) => l.split(" ").slice(0, 2).join(" ")))].filter((l) => l && !l.startsWith("windowsill ")).sort();

const MIT = `Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

const texts = new Map(); // text -> names
const plain = []; // without a file of their own, under a licence whose text is here anyway
const slint = [];
let slintText = "";
const put = (text, name) => {
  const key = text.replace(/\r/g, "").trim();
  texts.set(key, [...(texts.get(key) ?? []), name]);
};
for (const name of linked) {
  const [crate, v] = name.split(" ");
  const p = all.find((p) => p.name === crate && "v" + p.version === v);
  if (!p) throw new Error(`cargo metadata does not know ${name}`);
  const licence = p.license ?? "";
  if (licence.includes("LicenseRef-Slint-Royalty-free-2.0")) {
    slint.push(name);
    if (crate === "slint") slintText = readFileSync(join(dirname(p.manifest_path), "LICENSES", "LicenseRef-Slint-Royalty-free-2.0.md"), "utf8").replace(/\r/g, "").trim();
    continue;
  }
  const dir = dirname(p.manifest_path);
  let files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|copyright|unlicense)/i.test(f) && statSync(join(dir, f)).isFile());
  // where we may choose, MIT is the shortest
  const mit = files.filter((f) => /mit/i.test(f));
  if (mit.length && /\bMIT\b/.test(licence) && !licence.includes("AND")) files = mit;
  if (files.length) for (const f of files) put(readFileSync(join(dir, f), "utf8"), name);
  else if (/Apache-2\.0|BSL-1\.0/.test(licence)) plain.push(`${name} (${licence.includes("Apache-2.0") ? "Apache-2.0" : "BSL-1.0"})`);
  else if (licence === "MIT") put(`MIT License\n\nCopyright (c) ${p.authors.join(", ") || `the authors of ${crate}`}\n\n${MIT}`, name);
  else throw new Error(`no licence text for ${name}: ${licence}`);
}
const list = (names) => names.map((n) => `- ${n}`).join("\n");
const read = (f) => readFileSync(join(import.meta.dirname, "..", f), "utf8").replace(/\r/g, "").trim();
const inText = "The text is in [assets/mdi-license.txt](assets/mdi-license.txt).";
const others = read("THIRD-PARTY.md");
if (!others.includes(inText)) throw new Error("THIRD-PARTY.md no longer says where the Apache License is");
const out = [
  `

------------------------------------------------------------------------

${others.replace(inText, "The text is at the end of this part.")}

## The text of the Apache License 2.0

~~~text
${read("assets/mdi-license.txt")}
~~~`,
  "## Rust libraries",
  "The programs contain the libraries below, and the Rust standard library (Copyright (c) The Rust Project Contributors,\nMIT or Apache License 2.0).",
  `### Slint\n\nBy SixtyFPS GmbH, https://slint.dev, under the license below.\n\n${list(slint)}\n\n~~~text\n${slintText}\n~~~`,
  `### Without a notice of their own\n\nThe text of the Apache License 2.0 is above, that of the Boost Software License 1.0 at\nhttps://www.boost.org/LICENSE_1_0.txt.\n\n${list(plain)}`,
];
for (const [text, names] of texts) out.push(`### ${names.join(", ")}\n\n~~~text\n${text}\n~~~`);
if (!slintText) throw new Error("no licence text for slint");
const text = out.join("\n\n") + "\n";
if (process.argv[2]) appendFileSync(process.argv[2], text);
else process.stdout.write(text);
