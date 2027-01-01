import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DOCS_SITE = path.resolve(__dirname, '../../..');

const ADMONITION_TYPES = ['info', 'tip', 'note', 'warning', 'caution', 'danger', 'success', 'secondary', 'important'];
const OPENING = new RegExp(`^:::(${ADMONITION_TYPES.join('|')})(.*)$`);
const TITLE = /^\s*\[[^\]]*\]\s*(?:\{[^}]*\})?\s*$/;
const ATTRS_ONLY = /^\s*\{[^}]*\}\s*$/;
const CLOSING = /^\s*:::\s*$/;

function findAdmonitionProblems(content: string, file = '<input>'): string[] {
  const problems: string[] = [];
  let fence: { char: string; length: number } | undefined;
  const open: number[] = [];

  const lines = content.split(/\r?\n/);
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    const lineNumber = index + 1;

    const fenceMatch = line.match(/^\s*(`{3,}|~{3,})(.*)$/);
    if (fenceMatch) {
      const marker = fenceMatch[1];
      if (!fence) {
        fence = { char: marker[0], length: marker.length };
        continue;
      }
      if (marker[0] === fence.char && marker.length >= fence.length && fenceMatch[2].trim() === '') {
        fence = undefined;
        continue;
      }
    }
    if (fence) continue;

    const indentation = line.match(/^[ \t]*/)?.[0] ?? '';
    if (indentation.length >= 4 || indentation.includes('\t')) continue;

    const trimmed = line.trim();
    if (trimmed === '') continue;

    if (CLOSING.test(line)) {
      if (open.length === 0) {
        problems.push(`${file}:${lineNumber}: closing ::: has no matching admonition`);
      } else {
        open.pop();
      }
      continue;
    }

    const opening = OPENING.exec(trimmed);
    if (!opening) continue;

    const [, type, rest] = opening;
    if (rest.trim() !== '' && !TITLE.test(rest) && !ATTRS_ONLY.test(rest)) {
      problems.push(
        `${file}:${lineNumber}: malformed :::${type} title; use :::${type}[Title] (or bare :::${type})`,
      );
    }
    open.push(lineNumber);
  }

  for (const line of open) {
    problems.push(`${file}:${line}: admonition is never closed`);
  }

  return problems;
}

function markdownFiles(dir: string): string[] {
  if (!fs.existsSync(dir)) return [];
  const files: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...markdownFiles(full));
    } else if (entry.isFile() && /\.mdx?$/.test(entry.name)) {
      files.push(full);
    }
  }
  return files;
}

describe('admonitions', () => {
  it('uses bracketed titles in docs and versioned docs', () => {
    const roots = [path.join(DOCS_SITE, 'docs'), path.join(DOCS_SITE, 'versioned_docs')];
    const problems = roots
      .flatMap(markdownFiles)
      .flatMap((file) => findAdmonitionProblems(fs.readFileSync(file, 'utf8'), path.relative(DOCS_SITE, file)));

    expect(problems).toEqual([]);
  });

  it('detects legacy space-separated titles', () => {
    expect(findAdmonitionProblems(':::note Same API shape\nBody\n:::')).toEqual([
      '<input>:1: malformed :::note title; use :::note[Title] (or bare :::note)',
    ]);
  });

  it('accepts bracketed titles, bare admonitions, and attributes', () => {
    const content = [
      ':::note[Same API shape]',
      'Body',
      ':::',
      ':::tip',
      'Bare',
      ':::',
      ':::info[Title]{#anchor .custom}',
      'Body',
      ':::',
    ].join('\n');
    expect(findAdmonitionProblems(content)).toEqual([]);
  });

  it('ignores admonition-like text inside fenced code blocks', () => {
    const content = ['```md', ':::note Same API shape', ':::info[Not parsed]', '```'].join('\n');
    expect(findAdmonitionProblems(content)).toEqual([]);
  });

  it('detects unclosed and unmatched admonitions', () => {
    expect(findAdmonitionProblems(':::note[Open]\nBody')).toEqual(['<input>:1: admonition is never closed']);
    expect(findAdmonitionProblems(':::')).toEqual(['<input>:1: closing ::: has no matching admonition']);
  });
});
