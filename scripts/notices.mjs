// `npm run notices`: THIRD-PARTY-NOTICES.md — every Rust crate and JavaScript package built into
// the app, grouped by license, plus the OCR models. `npm run installer` writes it before building
// and the installer puts it next to lLLM.exe (bundle.resources in tauri.conf.json).
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
export const NOTICES_FILE = join(root, 'THIRD-PARTY-NOTICES.md');

/** Ids of the crates linked into the app: normal dependencies from the root, never dev or build ones. */
export function shipped(resolve) {
  const nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const walk = (id) => {
    for (const dep of nodes.get(id)?.deps ?? []) {
      if (!dep.dep_kinds.some((k) => k.kind === null) || seen.has(dep.pkg)) continue;
      seen.add(dep.pkg);
      walk(dep.pkg);
    }
  };
  walk(resolve.root);
  return seen;
}

const OCR = `## Apache-2.0 — OCR models

- PaddleOCR PP-OCRv6 small (text detection and recognition), © PaddlePaddle Authors, Apache-2.0 —
  https://huggingface.co/PaddlePaddle (built into lLLM.exe for reading scanned PDFs)
`;

/** License files kept in a package's folder (LICENSE, LICENSE-MIT, COPYING, NOTICE…). */
function licenseTexts(dir) {
  if (!dir || !existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((f) => /^(licen[cs]e|copying|notice)([-._].*)?$/i.test(f))
    .sort()
    .map((f) => readFileSync(join(dir, f), 'utf8').replace(/\r\n/g, '\n').trim());
}

/** The full texts, each distinct one once, headed by every part that ships it. */
export function textsSection(parts) {
  const byText = new Map();
  for (const p of parts) {
    for (const text of p.texts ?? [])
      byText.set(text, [...(byText.get(text) ?? []), `${p.name} ${p.version}`]);
  }
  if (!byText.size) return '';
  const blocks = [...byText].map(
    ([text, names]) => `### ${names.join(', ')}\n\n\`\`\`text\n${text}\n\`\`\`\n`,
  );
  return ['# License texts', '', ...blocks].join('\n');
}

/** The notice text: one section per license, its parts sorted by name. */
export function noticesText({ crates, packages }) {
  const groups = new Map();
  const add = (license, line) => {
    const key = license?.trim() || '(see the project)';
    groups.set(key, [...(groups.get(key) ?? []), line]);
  };
  const where = (repository) => (repository ? ` — ${repository}` : '');
  for (const c of crates) add(c.license, `- ${c.name} ${c.version}${where(c.repository)}`);
  for (const p of packages)
    add(p.license, `- ${p.name} ${p.version} (JavaScript)${where(p.repository)}`);
  const sections = [...groups.keys()]
    .sort((a, b) => groups.get(b).length - groups.get(a).length || a.localeCompare(b))
    .map((license) => `## ${license}\n\n${groups.get(license).sort().join('\n')}\n`);
  return [
    '# Third-party software in lLLM',
    '',
    'lLLM is released under the MIT License (LICENSE). It is built with the open-source parts listed',
    'below; each keeps its own license, named in the section heading. The license texts the parts',
    'ship with follow the list; a part without one is covered by the text at its address.',
    '',
    OCR,
    ...sections,
    textsSection([...crates, ...packages]),
  ].join('\n');
}

function crates() {
  const out = spawnSync(
    'cargo',
    ['metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc'],
    { cwd: join(root, 'src-tauri'), encoding: 'utf8', maxBuffer: 1 << 28 },
  );
  if (out.status !== 0) throw new Error(`cargo metadata: ${out.stderr}`);
  const meta = JSON.parse(out.stdout);
  const ids = shipped(meta.resolve);
  return meta.packages
    .filter((p) => ids.has(p.id))
    .map((p) => ({ ...p, texts: licenseTexts(dirname(p.manifest_path)) }));
}

function packages() {
  const modules = join(root, 'frontend', 'node_modules');
  const found = new Map();
  const visit = (name) => {
    const file = join(modules, name, 'package.json');
    if (found.has(name) || !existsSync(file)) return;
    const pkg = JSON.parse(readFileSync(file, 'utf8'));
    const repository = typeof pkg.repository === 'string' ? pkg.repository : pkg.repository?.url;
    found.set(name, {
      name,
      version: pkg.version,
      license: typeof pkg.license === 'string' ? pkg.license : pkg.license?.type,
      repository: repository?.replace(/^git\+/, '').replace(/\.git$/, ''),
      texts: licenseTexts(join(modules, name)),
    });
    Object.keys(pkg.dependencies ?? {}).forEach(visit);
  };
  const app = JSON.parse(readFileSync(join(root, 'frontend', 'package.json'), 'utf8'));
  Object.keys(app.dependencies).forEach(visit);
  return [...found.values()];
}

export function writeNotices() {
  writeFileSync(NOTICES_FILE, noticesText({ crates: crates(), packages: packages() }));
  return NOTICES_FILE;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  console.log(writeNotices());
}
