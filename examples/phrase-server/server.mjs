#!/usr/bin/env node
// Minimal reference server for Quicktext team phrases (docs/cloud-phrases.md §7).
// Zero dependencies, Node.js 18+. Serves one phrase table and its images, read-only:
//
//   GET /integrations/quick-text/v1/phrase-table          -> phrase-table.json (ETag / 304)
//   GET /integrations/quick-text/v1/phrase-assets/{asset} -> assets/{asset}
//
// Both need `Authorization: Bearer <key>`. Keys come from QUICKTEXT_SYNC_KEYS (comma separated).
// Edit phrase-table.json and bump `revision`; clients pick it up on their next sync.
//
// This is plain HTTP. Clients only accept http:// for localhost, so put it behind a TLS reverse
// proxy (nginx, Caddy, ...) for real use.
//
//   QUICKTEXT_SYNC_KEYS=change-me node server.mjs
//   PORT=8787 DATA_DIR=./data QUICKTEXT_SYNC_KEYS=k1,k2 node server.mjs

import { createServer } from 'node:http';
import { createHash, timingSafeEqual } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const PORT = Number(process.env.PORT ?? 8787);
const HOST = process.env.HOST ?? '127.0.0.1';
const DATA_DIR = process.env.DATA_DIR ?? dirname(fileURLToPath(import.meta.url));
const KEYS = (process.env.QUICKTEXT_SYNC_KEYS ?? '')
  .split(',')
  .map((k) => k.trim())
  .filter(Boolean);

const TABLE_PATH = '/integrations/quick-text/v1/phrase-table';
const ASSET_PREFIX = '/integrations/quick-text/v1/phrase-assets/';
const ASSET_NAME = /^[a-f0-9]{64}\.(png|jpg|gif|bmp|webp)$/;
const MIME = {
  png: 'image/png',
  jpg: 'image/jpeg',
  gif: 'image/gif',
  bmp: 'image/bmp',
  webp: 'image/webp',
};
const MAX_RULES = 2000;
const MAX_TABLE_BYTES = 2 * 1024 * 1024;

if (KEYS.length === 0) {
  console.error('Set QUICKTEXT_SYNC_KEYS to one or more sync keys (comma separated).');
  process.exit(1);
}

const digest = (s) => createHash('sha256').update(s).digest();
const KEY_DIGESTS = KEYS.map(digest);

function authorized(req) {
  const m = /^Bearer (.+)$/.exec(req.headers.authorization ?? '');
  if (!m) return false;
  const got = digest(m[1]);
  return KEY_DIGESTS.some((d) => timingSafeEqual(d, got));
}

function send(res, status, body = '', headers = {}) {
  res.writeHead(status, headers);
  res.end(body);
}

const json = (res, status, obj) =>
  send(res, status, JSON.stringify(obj), { 'Content-Type': 'application/json; charset=utf-8' });

/** Reads and checks phrase-table.json; the checks mirror what clients enforce (§1). */
async function loadTable() {
  const bytes = await readFile(join(DATA_DIR, 'phrase-table.json'));
  if (bytes.length > MAX_TABLE_BYTES)
    throw new Error(`phrase-table.json is over ${MAX_TABLE_BYTES} bytes`);
  const table = JSON.parse(bytes.toString('utf8'));
  if (table.format !== 'quicktext-cloud-phrases')
    throw new Error('format must be "quicktext-cloud-phrases"');
  if (table.schema_version !== 1) throw new Error('schema_version must be 1');
  if (!Array.isArray(table.rules)) throw new Error('rules must be an array');
  if (table.rules.length > MAX_RULES) throw new Error(`more than ${MAX_RULES} rules`);
  return bytes;
}

createServer(async (req, res) => {
  const path = new URL(req.url ?? '/', 'http://localhost').pathname;
  if (req.method !== 'GET') return json(res, 405, { error: 'method_not_allowed' });
  if (path !== TABLE_PATH && !path.startsWith(ASSET_PREFIX))
    return json(res, 404, { error: 'not_found' });
  if (!authorized(req)) return json(res, 401, { error: 'unauthorized' });

  try {
    if (path === TABLE_PATH) {
      const bytes = await loadTable();
      const etag = `"${createHash('sha256').update(bytes).digest('hex').slice(0, 32)}"`;
      if (req.headers['if-none-match'] === etag) return send(res, 304, '', { ETag: etag });
      return send(res, 200, bytes, {
        'Content-Type': 'application/json; charset=utf-8',
        ETag: etag,
        'Cache-Control': 'private, no-cache',
      });
    }

    const asset = path.slice(ASSET_PREFIX.length);
    if (!ASSET_NAME.test(asset)) return json(res, 404, { error: 'asset_not_found' });
    let bytes;
    try {
      bytes = await readFile(join(DATA_DIR, 'assets', asset));
    } catch {
      return json(res, 404, { error: 'asset_not_found' });
    }
    // The name is the SHA-256 of the content; refuse a file that does not match it.
    if (createHash('sha256').update(bytes).digest('hex') !== asset.split('.')[0]) {
      console.error(`assets/${asset}: content does not match its name`);
      return json(res, 404, { error: 'asset_not_found' });
    }
    return send(res, 200, bytes, {
      'Content-Type': MIME[asset.split('.')[1]],
      'Cache-Control': 'private, max-age=31536000, immutable',
    });
  } catch (err) {
    console.error(err);
    return json(res, 500, { error: 'server_error' });
  }
}).listen(PORT, HOST, () => {
  console.log(`Quicktext phrase server on http://${HOST}:${PORT} (data: ${DATA_DIR})`);
});
