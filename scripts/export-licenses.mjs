import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const output = path.join(root, '.artifacts', 'dependency-licenses');
fs.mkdirSync(path.dirname(output), { recursive: true });
const artifactRoot = fs.realpathSync(path.dirname(output));
if (!artifactRoot.startsWith(fs.realpathSync(root) + path.sep) || path.basename(output) !== 'dependency-licenses') throw new Error('Unsafe generated license directory.');
if (fs.existsSync(output)) {
  if (fs.lstatSync(output).isSymbolicLink()) throw new Error('License output must not be a link.');
  fs.rmSync(output, { recursive: true });
}
fs.mkdirSync(output, { recursive: true });
const noticeRoot = path.join(root, 'third-party', 'licenses');
for (const notice of JSON.parse(fs.readFileSync(path.join(noticeRoot, 'provenance.json'), 'utf8'))) {
  const source = path.resolve(noticeRoot, notice.package, notice.file);
  if (!source.startsWith(noticeRoot + path.sep)) throw new Error('Invalid notice path.');
  if (createHash('sha256').update(fs.readFileSync(source)).digest('hex') !== notice.sha256) throw new Error(`Reviewed notice changed: ${notice.package}/${notice.file}`);
}
const inventory = new Map();
const missing = [];
const licenseName = /^(licen[cs]e.*|copying.*|copyright.*|notice.*|unlicense)$/i;

function collect(directory, destination, relative = '') {
  const copied = [];
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const source = path.join(directory, entry.name);
    const target = path.join(destination, relative, entry.name);
    if (entry.isFile() && licenseName.test(entry.name)) {
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.copyFileSync(source, target);
      copied.push(path.relative(destination, target).replaceAll('\\', '/'));
    } else if (entry.isDirectory() && /^(licenses?|vendor|third[_-]?party)$/i.test(entry.name)) {
      copied.push(...collect(source, destination, path.join(relative, entry.name)));
    }
  }
  return copied;
}

function add(ecosystem, name, version, directory, license, repository) {
  const id = `${ecosystem}/${name}@${version}`;
  if (inventory.has(id)) return;
  const destination = path.join(output, ecosystem, `${name.replaceAll(/[^a-zA-Z0-9._-]/g, '-')}-${version}`);
  const files = collect(directory, destination);
  const fallback = path.join(root, 'third-party', 'licenses', `${name.replaceAll(/[^a-zA-Z0-9._-]/g, '-')}-${version}`);
  if (files.length === 0 && fs.existsSync(fallback)) files.push(...collect(fallback, destination));
  if (files.length === 0) missing.push(id);
  inventory.set(id, { ecosystem, name, version, license, repository,
    sourceArchive: ecosystem === 'rust' ? `https://crates.io/api/v1/crates/${name}/${version}/download` : `https://registry.npmjs.org/${name}/-/${name.split('/').at(-1)}-${version}.tgz`,
    files: files.map(file => path.relative(output, path.join(destination, file)).replaceAll('\\', '/')) });
}

for (const manifest of ['Cargo.toml', 'engine/Cargo.toml']) {
  const metadata = spawnSync('cargo', ['metadata', '--locked', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc', '--manifest-path', path.join(root, manifest)], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (metadata.status !== 0) throw new Error(metadata.stderr || 'Cargo metadata failed.');
  const graph = JSON.parse(metadata.stdout);
  const nodes = new Map(graph.resolve.nodes.map(node => [node.id, node]));
  const reachable = new Set();
  const pending = [graph.resolve.root];
  while (pending.length) {
    const id = pending.pop();
    if (!id || reachable.has(id)) continue;
    reachable.add(id);
    pending.push(...(nodes.get(id)?.dependencies || []));
  }
  for (const pkg of graph.packages.filter(pkg => pkg.source && reachable.has(pkg.id))) {
    add('rust', pkg.name, pkg.version, path.dirname(pkg.manifest_path), pkg.license, pkg.repository);
  }
}

const lock = JSON.parse(fs.readFileSync(path.join(root, 'ui/package-lock.json'), 'utf8'));
for (const [location, pkg] of Object.entries(lock.packages)) {
  if (!location.startsWith('node_modules/') || pkg.dev) continue;
  const directory = path.join(root, 'ui', location);
  if (!fs.existsSync(path.join(directory, 'package.json'))) throw new Error(`Run npm ci: missing production dependency ${location}.`);
  const installed = JSON.parse(fs.readFileSync(path.join(directory, 'package.json'), 'utf8'));
  if (installed.version !== pkg.version) throw new Error(`Run npm ci: ${installed.name} does not match the lockfile.`);
  add('npm', installed.name, installed.version, directory, installed.license, installed.repository?.url || installed.repository || null);
}
const entries = [...inventory.values()].sort((a, b) => `${a.ecosystem}/${a.name}`.localeCompare(`${b.ecosystem}/${b.name}`));
if (missing.length) throw new Error(`No license text found for ${missing.join(', ')}. Add reviewed upstream notices under third-party/licenses before packaging.`);
fs.writeFileSync(path.join(output, 'inventory.json'), JSON.stringify(entries, null, 2) + '\n');
fs.writeFileSync(path.join(output, 'MPL-SOURCES.txt'), 'Unmodified MPL-covered dependency source archives (available under their included MPL notices):\n\n' + entries.filter(entry => entry.license?.includes('MPL')).map(entry => `${entry.name} ${entry.version}\n${entry.sourceArchive}\n`).join('\n'));
fs.writeFileSync(path.join(output, 'README.txt'), 'Third-party license texts for the Windows dependency graphs and production frontend dependencies.\nIncludes build dependencies for transparency. Not every listed crate is linked into the executable.\nSee inventory.json for package versions, declared licenses, and source repositories.\nModel weights and the separately installed llama.cpp server have their own terms and are not included.\n');
console.log(`Exported license texts for ${entries.length} dependencies to ${output}.`);
