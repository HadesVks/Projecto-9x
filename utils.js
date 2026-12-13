import fs from 'fs';

/**
 * Normalizes a TikTok or YouTube handle string by trimming, stripping leading '@',
 * and discarding path/query/whitespace suffixes.
 */
export function cleanHandle(raw) {
  return String(raw || '').trim().replace(/^@+/, '').split(/[/?#\s]/)[0] || '';
}

/**
 * Word-wraps text to `maxChars` per line, optionally preserving explicit paragraph breaks
 * or capping total output lines via `maxLines`.
 */
export function wrapText(rawText, maxChars = 36, { preserveParagraphs = true, maxLines = 0 } = {}) {
  const clean = String(rawText || '').trim();
  if (!clean) return '';
  const blocks = preserveParagraphs ? clean.split(/\r?\n/) : [clean];
  const lines = [];
  for (const block of blocks) {
    const words = block.trim().split(/\s+/).filter(Boolean);
    let current = '';
    for (const w of words) {
      if (!current) {
        current = w;
      } else if (current.length + 1 + w.length <= maxChars) {
        current += ` ${w}`;
      } else {
        lines.push(current);
        current = w;
      }
    }
    if (current) lines.push(current);
  }
  const sliced = maxLines > 0 ? lines.slice(0, maxLines) : lines;
  return sliced.join('\n');
}

/**
 * Atomically writes `content` to `filePath` via a temp file + rename.
 */
export function atomicWriteFileSync(filePath, content, { encoding = 'utf-8', mode = undefined } = {}) {
  const tmp = `${filePath}.tmp`;
  const writeOpts = mode !== undefined ? { encoding, mode } : encoding;
  fs.writeFileSync(tmp, content, writeOpts);
  if (mode !== undefined) {
    fs.chmodSync(tmp, mode);
  }
  fs.renameSync(tmp, filePath);
}
