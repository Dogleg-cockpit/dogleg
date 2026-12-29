// Collects the licenses of everything a build contains into one file:
//
//   node scripts/notices.mjs [file]     (dist/licenses/third-party.txt)
//
// It stops when a library has a license that does not go with GPL-3.0. Run it
// after `npm ci`, with cargo in the path. scripts/build.ps1 does.
import { execFileSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";

// Fine inside a GPL-3.0 program. OFL-1.1 is for the fonts, which only lie
// beside it.
const FINE = new Set(
  (
    "MIT Apache-2.0 ISC BSD-2-Clause BSD-3-Clause Zlib 0BSD Unlicense " +
    "BSL-1.0 Unicode-3.0 CDLA-Permissive-2.0 OFL-1.1"
  ).split(" ")
);
// Has terms of its own, for which LICENSE-EXCEPTION.md makes room.
const SDK = "github.com/cig-oss/starcitizen-sdk";

// "(MIT OR Apache-2.0) AND Unicode-3.0", or "MIT/Apache-2.0" as some still say.
function fine(license) {
  const words = license
    .replace(/\s*\/\s*/g, " OR ")
    .replace(/ WITH [\w.-]+/g, "")
    .match(/\(|\)|[\w.-]+/g);
  let at = 0;
  const one = () => {
    if (words[at] !== "(") return FINE.has(words[at++]);
    at++;
    const good = any();
    at++;
    return good;
  };
  const all = () => {
    let good = one();
    while (words[at] === "AND") {
      at++;
      good = one() && good;
    }
    return good;
  };
  function any() {
    let good = all();
    while (words[at] === "OR") {
      at++;
      good = all() || good;
    }
    return good;
  }
  return any();
}

const used = [];
const meta = JSON.parse(
  execFileSync(
    "cargo",
    [
      "metadata",
      "--locked",
      "--format-version=1",
      "--filter-platform=x86_64-pc-windows-gnu",
    ],
    { maxBuffer: 1 << 28, encoding: "utf8" }
  )
);
const crates = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const walk = (id) => {
  if (seen.has(id)) return;
  seen.add(id);
  for (const dep of nodes.get(id).deps)
    // What only helps to build is not in the program.
    if (dep.dep_kinds.some((k) => k.kind === null)) walk(dep.pkg);
};
walk(meta.resolve.root);
for (const id of seen) {
  const p = crates.get(id);
  if (id === meta.resolve.root || p.source?.includes(SDK)) continue;
  used.push({
    name: `${p.name} ${p.version}`,
    license: p.license || "none given",
    from: p.repository || `https://crates.io/crates/${p.name}`,
    dir: dirname(p.manifest_path),
    by: p.authors.join(", "),
  });
}
const pages = new Set();
const page = (name) => {
  if (pages.has(name)) return;
  pages.add(name);
  const dir = join("node_modules", name);
  const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  used.push({
    name: `${name} ${p.version}`,
    license: p.license || "none given",
    from: p.homepage || p.repository?.url || "",
    dir,
  });
  Object.keys(p.dependencies || {}).forEach(page);
};
Object.keys(
  JSON.parse(readFileSync("package.json", "utf8")).dependencies
).forEach(page);

const wrong = used.filter((u) => !fine(u.license));
if (wrong.length) {
  console.error(
    "These do not go with GPL-3.0, or need a look:\n" +
      wrong.map((u) => `  ${u.name}: ${u.license}`).join("\n")
  );
  process.exit(1);
}

// The same text stands once, under the names of all that use it.
const texts = new Map();
const bare = [];
for (const u of used.sort((a, b) => a.name.localeCompare(b.name))) {
  const files = readdirSync(u.dir).filter((f) =>
    /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(f)
  );
  let found = false;
  for (const f of files) {
    let text;
    try {
      text = readFileSync(join(u.dir, f), "utf8");
    } catch {
      continue; // A folder.
    }
    text = text.replaceAll("\r\n", "\n").trim();
    if (!text) continue;
    found = true;
    texts.set(text, [...(texts.get(text) || []), u.name]);
  }
  if (!found) bare.push(u);
}
const line = "=".repeat(78);
const file = process.argv[2] || "dist/licenses/third-party.txt";
if (!existsSync(dirname(file))) mkdirSync(dirname(file), { recursive: true });
writeFileSync(
  file,
  [
    "Libraries in this program, and their licenses.",
    "The Star Citizen SDK has its own, in docs/CIG.",
    "",
    ...used.map((u) => `${u.name} | ${u.license} | ${u.from}`),
    ...(bare.length
      ? [
          "",
          "These come without the text. It is the MIT license, printed below for others:",
        ]
      : []),
    ...bare.map((u) => `${u.name} | ${u.license} | ${u.by || u.from}`),
    ...[...texts].flatMap(([text, names]) => [
      "",
      line,
      names.join(", "),
      line,
      "",
      text,
    ]),
    "",
  ].join("\n")
);
console.log(
  `${used.length} libraries, all fine with GPL-3.0. ${bare.length} without a text of their own.`
);
