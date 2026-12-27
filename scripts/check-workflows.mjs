// GitHub Actions supply-chain rules (DESIGN.md section 4.6).
// A repository-format checker for a closed YAML subset; actionlint checks GitHub syntax.
// Only the reviewed release workflow may request the three grants below.
// Usage: node scripts/check-workflows.mjs
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { isMain, ROOT, report } from './lib.mjs';

// Review the entire diff, including action updates, before replacing this pin with
// the SHA-256 of the complete UTF-8 LF file (including comments and final LF). See RELEASING.md.
const RELEASE_SHA256 = 'd58f9fd594fd34b1c907f85b73c7de808e3b33998bf07b33521e575d2da463a1';

function reviewedRelease(text) {
  return typeof text === 'string' && createHash('sha256').update(text).digest('hex') === RELEASE_SHA256;
}

function releaseWrite({ path, kind, quoted, value, inSequence }) {
  if (kind !== 'scalar' || quoted || inSequence || value !== 'write') return false;
  const [jobs, job, permissions, scope] = path;
  if (path.length !== 4 || jobs !== 'jobs' || permissions !== 'permissions') return false;
  return (
    (job === 'attest' && (scope === 'id-token' || scope === 'attestations')) ||
    (job === 'draft' && scope === 'contents')
  );
}

const EVENT_LISTS = new Set([
  'branches',
  'branches-ignore',
  'tags',
  'tags-ignore',
  'paths',
  'paths-ignore',
  'types',
  'workflows',
]);

// YAML quoting is decoded before checking values. Other scalar forms are deliberately unsupported.
function quoted(source) {
  const quote = source[0];
  let value = '';
  const escapes = {
    0: '\0',
    a: '\x07',
    b: '\b',
    t: '\t',
    n: '\n',
    v: '\v',
    f: '\f',
    r: '\r',
    e: '\x1b',
    ' ': ' ',
    '"': '"',
    '/': '/',
    '\\': '\\',
    N: '\u0085',
    _: '\u00a0',
    L: '\u2028',
    P: '\u2029',
  };
  for (let i = 1; i < source.length; i++) {
    const c = source[i];
    if (c === quote) {
      if (quote === "'" && source[i + 1] === "'") {
        value += "'";
        i++;
        continue;
      }
      return { value, end: i + 1 };
    }
    if (quote === '"' && c === '\\') {
      const escapeCode = source[++i];
      if (Object.hasOwn(escapes, escapeCode)) value += escapes[escapeCode];
      else if (['x', 'u', 'U'].includes(escapeCode)) {
        const width = { x: 2, u: 4, U: 8 }[escapeCode];
        const hex = source.slice(i + 1, i + 1 + width);
        const point = Number.parseInt(hex, 16);
        if (
          hex.length !== width ||
          !/^[\da-f]+$/i.test(hex) ||
          point > 0x10ffff ||
          (point >= 0xd800 && point <= 0xdfff)
        )
          return undefined;
        value += String.fromCodePoint(point);
        i += width;
      } else return undefined;
    } else value += c;
  }
  return undefined;
}

function withoutComment(source) {
  let quote;
  for (let i = 0; i < source.length; i++) {
    const c = source[i];
    if (quote) {
      if (quote === '"' && c === '\\') i++;
      else if (c === quote) {
        if (quote === "'" && source[i + 1] === "'") i++;
        else quote = undefined;
      }
    } else if (c === '"' || c === "'") quote = c;
    else if (c === '#' && (i === 0 || /\s/.test(source[i - 1]))) return source.slice(0, i).trimEnd();
  }
  return source.trimEnd();
}

function plainOrQuoted(source) {
  const s = source.trim();
  if (!s) return undefined;
  if (s[0] === '"' || s[0] === "'") {
    const q = quoted(s);
    return q && !s.slice(q.end).trim() ? { kind: 'scalar', value: q.value, quoted: true } : undefined;
  }
  if (/^[[\]{},#&*!|>'"%@`]/.test(s) || /^[-?:](?:\s|$)/.test(s)) return undefined;
  return { kind: 'scalar', value: s };
}

// Split flow collections only outside quotes; brackets inside quoted tag patterns are ordinary text.
function flowParts(source) {
  const parts = [];
  let start = 0;
  for (let i = 0; i < source.length; i++) {
    if (source[i] === '"' || source[i] === "'") {
      const q = quoted(source.slice(i));
      if (!q) return undefined;
      i += q.end - 1;
    } else if (/[[\]{}]/.test(source[i])) return undefined;
    else if (source[i] === ',') {
      parts.push(source.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(source.slice(start));
  return parts;
}

function listPath(path, isRelease) {
  if (path.length === 1 && path[0] === 'on') return !isRelease;
  if (path[0] === 'on' && path.length >= 3 && EVENT_LISTS.has(path.at(-1))) return true;
  return path.length === 3 && path[0] === 'jobs' && path[2] === 'needs';
}

function parseValue(source, path, isRelease) {
  const s = withoutComment(source).trim();
  if (!s) return { kind: 'mapping', value: '' };
  if (/^[|>](?:[+-][1-9]?|[1-9][+-]?)?$/.test(s)) return { kind: 'block', value: s };
  if (/^\{\s*\}$/.test(s)) return { kind: 'empty-map', value: '{}' };
  if (/^\[\s*\]$/.test(s)) return { kind: 'list', value: '[]', values: [] };
  if (s.startsWith('{') && s.endsWith('}') && path.at(-1) === 'permissions') {
    const parts = flowParts(s.slice(1, -1));
    if (!parts) return undefined;
    const entries = [];
    const keys = new Set();
    for (const part of parts) {
      const pair = part.trim().match(/^([A-Za-z_][A-Za-z0-9_-]*):\s*(.+)$/);
      const scalar = pair && plainOrQuoted(pair[2]);
      if (!pair || !scalar || keys.has(pair[1])) return undefined;
      keys.add(pair[1]);
      entries.push([pair[1], scalar.value]);
    }
    return { kind: 'permissions', value: s, entries };
  }
  if (s.startsWith('[') && s.endsWith(']') && listPath(path, isRelease)) {
    const parts = flowParts(s.slice(1, -1));
    if (!parts) return undefined;
    const values = parts.map(plainOrQuoted);
    if (values.some((v) => !v)) return undefined;
    return { kind: 'list', value: s, values: values.map((v) => v.value) };
  }
  return plainOrQuoted(s);
}

// Read expression code without literals. A quote escaped as '' and a quoted }} cannot close it.
function expressionCode(source, start, wrapped) {
  let literal = false;
  let code = '';
  for (let i = start; i < source.length; i++) {
    const c = source[i];
    if (literal) {
      if (c === "'") {
        if (source[i + 1] === "'") i++;
        else literal = false;
      }
    } else if (c === "'") {
      literal = true;
      code += ' ';
    } else if (wrapped && source.startsWith('}}', i)) return { code, end: i + 2, closed: true };
    else code += c;
  }
  return { code, end: source.length, closed: !wrapped && !literal };
}

function expressions(source, line, add, bare = false) {
  if (bare) {
    const result = expressionCode(source, 0, false);
    if (!result.closed) add(line, 'unsupported expression');
    if (/\bsecrets\b/i.test(result.code)) add(line, 'uses a secret context');
    return;
  }
  let cursor = 0;
  for (;;) {
    const start = source.indexOf('${{', cursor);
    if (start < 0) break;
    const at = line + (source.slice(0, start).match(/\n/g)?.length ?? 0);
    const result = expressionCode(source, start + 3, true);
    if (!result.closed) add(at, 'unsupported expression');
    if (/\bsecrets\b/i.test(result.code)) add(at, 'uses a secret context');
    cursor = result.end;
  }
}

/** Findings for one workflow in the repository's restricted YAML format. */
export function checkWorkflow(name, text) {
  const findings = new Set();
  const add = (line, message) => findings.add(`${name}:${line}: ${message}`);
  const isRelease = name === 'release.yml';
  const reviewed = isRelease && reviewedRelease(text);
  const nodes = [];
  const root = { path: [], indent: -1, kind: 'mapping', keys: new Set() };
  const stack = [root];
  const lines = String(text ?? '').split(/\r?\n/);
  const rawExpressions = [...lines];
  let block;
  const finishBlock = () => {
    if (block?.key === 'if') expressions(block.body.join('\n'), block.line + 1, add, true);
    block = undefined;
  };
  const unsupported = (n) => add(n, 'unsupported syntax');
  for (const [i, line] of lines.entries()) {
    const n = i + 1;
    const whitespace = line.match(/^\s*/)[0];
    const indent = whitespace.length;
    if (block) {
      if (!line.trim()) {
        block.body.push('');
        continue;
      }
      if (block.content === undefined && indent > block.indent) block.content = indent;
      if (block.content !== undefined && indent >= block.content) {
        block.body.push(line.slice(block.content));
        continue;
      }
      finishBlock();
    }
    if (!line.trim() || line.trimStart().startsWith('#')) continue;
    if (/[^ ]/.test(whitespace)) {
      unsupported(n);
      continue;
    }
    const trimmed = line.slice(indent);
    const sequence = trimmed.startsWith('- ');
    if (sequence && indent === 0) {
      unsupported(n);
      continue;
    }
    const source = sequence ? trimmed.slice(2) : trimmed;
    while (stack.length > 1 && stack.at(-1).indent >= indent) stack.pop();
    let parent = stack.at(-1);
    if (parent.kind !== 'mapping' && parent.kind !== 'item') {
      unsupported(n);
      continue;
    }
    if (
      (parent === root && indent !== 0) ||
      (parent.childIndent !== undefined && parent.childIndent !== indent)
    ) {
      unsupported(n);
      continue;
    }
    if (parent.childType !== undefined && parent.childType !== (sequence ? 'sequence' : 'mapping')) {
      unsupported(n);
      continue;
    }
    parent.childIndent = indent;
    parent.childType = sequence ? 'sequence' : 'mapping';
    const match = source.match(/^([A-Za-z_][A-Za-z0-9_-]*):(?:\s+(.*)|\s*)$/);
    if (sequence && !match) {
      const scalar = plainOrQuoted(withoutComment(source));
      if (!listPath(parent.path, isRelease) || !scalar) {
        unsupported(n);
        continue;
      }
      parent.values ??= [];
      parent.values.push(scalar.value);
      expressions(scalar.value, n, add);
      if (scalar.quoted) {
        const q = quoted(source.trimStart());
        rawExpressions[i] = q ? source.trimStart().slice(q.end) : '';
      }
      // Keep scalar items on the stack so an indented continuation cannot become a sibling key.
      stack.push({ kind: 'scalar', indent, path: parent.path });
      continue;
    }
    if (!match) {
      unsupported(n);
      continue;
    }
    if (sequence) {
      parent = { kind: 'item', indent, path: parent.path, childIndent: indent + 2, keys: new Set() };
      stack.push(parent);
    }
    const key = match[1];
    const path = [...parent.path, key];
    const sourceValue = match[2] ?? '';
    const parsed = parseValue(sourceValue, path, isRelease);
    if (!parsed) {
      unsupported(n);
      continue;
    }
    const node = { ...parsed, key, path, line: n, indent: indent + (sequence ? 2 : 0), keys: new Set() };
    // Sequence items share their parent's path. A grant must use block mappings throughout.
    node.inSequence = stack.some((ancestor) => ancestor.kind === 'item');
    if (parent.keys.has(key)) add(n, 'unsupported duplicate key');
    parent.keys.add(key);
    nodes.push(node);
    stack.push(node);
    if (key.toLowerCase() === 'secrets') add(n, 'uses a secret context');
    // Scan decoded quoted values, retaining raw comments for the whole-source scan below.
    // Mask their source spelling so YAML-escaped expression quotes are not evaluated a second time.
    if (parsed.quoted) {
      expressions(parsed.value, n, add);
      const prefix = line.indexOf(':') + 1;
      const rawValue = sourceValue.trimStart();
      const q = quoted(rawValue);
      const comment = q ? rawValue.slice(q.end) : '';
      rawExpressions[i] = `${line.slice(0, prefix)} ${comment}`;
    }
    if (parsed.kind === 'list') {
      for (const value of parsed.values) expressions(value, n, add);
      // Each list item was decoded separately; keep only its raw trailing comment here.
      rawExpressions[i] = sourceValue.slice(withoutComment(sourceValue).length);
    }
    if (key === 'if' && parsed.kind === 'scalar') expressions(parsed.value, n, add, true);
    if (parsed.kind === 'block') {
      const digit = parsed.value.match(/[1-9]/)?.[0];
      block = {
        key,
        line: n,
        indent: node.indent,
        content: digit ? node.indent + Number(digit) : undefined,
        body: [],
      };
    }
  }
  finishBlock();
  expressions(rawExpressions.join('\n'), 1, add);

  const permission = (node, grant, valid) => {
    if (valid.includes(grant)) return;
    if (reviewed && releaseWrite(node)) return;
    if (grant !== 'write' && grant !== 'write-all') add(node.line, 'unsupported permission syntax');
    else if (node.path[0] === 'permissions') add(node.line, 'top-level write permissions are forbidden');
    else if (grant === 'write-all') add(node.line, 'write-all permission is forbidden');
    else add(node.line, 'asks for write permission');
  };
  for (const node of nodes) {
    const { key, value, path, line: n } = node;
    if (key === 'pull_request_target' || (key === 'on' && /\bpull_request_target\b/.test(value)))
      add(n, 'pull_request_target runs untrusted code with secrets; use pull_request');
    if (key.toLowerCase() === 'permissions' && key !== 'permissions') unsupported(n);
    if (key === 'permissions') {
      if (node.entries) {
        for (const [scope, grant] of node.entries) {
          if (scope.toLowerCase() === 'secrets') add(n, 'uses a secret context');
          permission(node, grant, ['read', 'none']);
        }
      } else if (node.kind !== 'mapping' && node.kind !== 'empty-map') permission(node, value, ['read-all']);
    } else if (path.includes('permissions')) permission(node, value, ['read', 'none']);
    if (key === 'uses') {
      const ref = value;
      if (node.kind !== 'scalar' || (!ref.startsWith('./') && !/^[\w.-]+\/[\w./-]+@[0-9a-f]{40}$/.test(ref)))
        add(n, 'action is not pinned to a full commit hash');
      const action = ref.split('@')[0].toLowerCase();
      if (isRelease && /^(actions\/cache(?:\/|$)|swatinem\/rust-cache$)/.test(action))
        add(n, 'release workflows cannot use cache actions');
    }
    if (isRelease && key === 'cache' && path.includes('steps') && path.includes('with'))
      add(n, 'release workflows cannot use a cache input');
  }
  if (!nodes.some((x) => x.path.length === 1 && x.key === 'permissions'))
    findings.add(`${name}: no top-level "permissions:" (use contents: read)`);
  if (isRelease) {
    const trigger = nodes.find((x) => x.path.length === 1 && x.key === 'on');
    const events = nodes.filter((x) => x.path.length === 2 && x.path[0] === 'on');
    if (!trigger || trigger.value || !events.length)
      findings.add(`${name}: release trigger must be a block mapping of tags and/or workflow_dispatch`);
    for (const event of events) {
      if (!['push', 'workflow_dispatch'].includes(event.key))
        add(event.line, 'release trigger is not permitted');
      if (event.key === 'push') {
        const filters = nodes.filter(
          (x) => x.path.length === 3 && x.path[0] === 'on' && x.path[1] === 'push',
        );
        const tags = filters.find((x) => x.key === 'tags');
        if (
          event.value ||
          filters.some((x) => x.key !== 'tags') ||
          !tags ||
          !(tags.values?.some((v) => v.trim()) || (tags.kind === 'scalar' && tags.value.trim()))
        )
          add(event.line, 'push trigger requires a nonempty tags filter only');
      }
    }
  }
  return [...findings];
}

/** Repository policy also requires the reviewed workflow, even if no file requests writes. */
export function checkWorkflows(files) {
  const findings = files.size ? [] : ['.github/workflows: no workflows found'];
  if (!reviewedRelease(files.get('release.yml')))
    findings.push('.github/workflows: missing or changed reviewed release.yml');
  for (const [name, text] of files) findings.push(...checkWorkflow(name, text));
  return findings;
}

function main() {
  const dir = join(ROOT, '.github', 'workflows');
  const files = new Map();
  if (existsSync(dir)) {
    for (const name of readdirSync(dir)) {
      if (/\.ya?ml$/i.test(name)) files.set(name, readFileSync(join(dir, name), 'utf8'));
    }
  }
  report('workflows', checkWorkflows(files));
}

if (isMain(import.meta.url)) main();
