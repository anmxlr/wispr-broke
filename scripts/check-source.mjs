import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { posix } from 'node:path';
import { fileURLToPath } from 'node:url';

// Check the index so a forced add cannot bypass .gitignore.
const root = fileURLToPath(new URL('../', import.meta.url));
const tracked = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8' });
const files = new Set(tracked.split('\0').filter(Boolean));
const rejected = [
  /\.(exe|dll|pdb|dmp|zip|gguf|safetensors|onnx|pt|pth|part|wav|pcm|flac|mp3|m4a|webm|log|pfx|p12|pem|key)$/i,
  /(^|\/)(recordings|node_modules|target|\.artifacts|dist)\//i,
  /(^|\/)(\.env(?:\..*)?|history\.json.*|settings\.json.*|settings\..*\.json)$/i,
];
const allowed = new Set(['capabilities/settings.json', '.env.example']);
const errors = [];
for (const file of files) {
  if (!allowed.has(file) && rejected.some(pattern => pattern.test(file))) {
    errors.push('Remove private or generated file from Git: ' + file);
  }
  if (!file.endsWith('.md')) continue;
  const text = readFileSync(posix.join(root, file), 'utf8');
  for (const match of text.matchAll(/\]\(([^)\s]+)\)|(?:src|srcset)="([^"]+)"/g)) {
    const link = (match[1] ?? match[2]).split(/[?#]/)[0];
    if (!link || /^(?:https?:|mailto:)/i.test(link)) continue;
    const target = posix.join(posix.dirname(file), link).replace(/\/$/, '');
    if (!files.has(target) && ![...files].some(path => path.startsWith(target + '/'))) {
      errors.push(file + ': missing tracked link target ' + link);
    }
  }
}
if (errors.length) throw new Error(errors.join('\n'));
console.log('Checked tracked paths and local documentation links in ' + files.size + ' files.');
