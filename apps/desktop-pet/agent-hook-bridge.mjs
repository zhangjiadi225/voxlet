#!/usr/bin/env node
/**
 * Zero-dependency local HTTP + SSE bridge for Voxlet Desktop Pet.
 *
 * Endpoints:
 *   GET  /health  -> { ok, clients, lastEvent }
 *   GET  /events  -> Server-Sent Events stream consumed by `src/App.tsx`
 *   POST /event   -> { actorId?, state?, text?, emoji?, durationMs?, packet?, packets? }
 */

import http from 'node:http';

const HOST = '127.0.0.1';
const PORT = Number(process.env.PORT || 4729);
const MAX_BODY_BYTES = 64 * 1024;
const ALLOWED_STATES = new Set([
  'idle',
  'thinking',
  'coding',
  'talking',
  'celebrate',
  'error',
  'sleeping',
]);

/** @type {Set<http.ServerResponse>} */
const clients = new Set();
/** @type {Record<string, unknown> | null} */
let lastEvent = null;

function setCors(res) {
  res.setHeader('Access-Control-Allow-Origin', '*');
  res.setHeader('Access-Control-Allow-Methods', 'GET, POST, OPTIONS');
  res.setHeader('Access-Control-Allow-Headers', 'Content-Type');
}

function sendJson(res, status, payload) {
  setCors(res);
  res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8' });
  res.end(JSON.stringify(payload));
}

function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    let total = 0;
    const chunks = [];
    req.on('data', (chunk) => {
      total += chunk.length;
      if (total > MAX_BODY_BYTES) {
        reject(new Error('payload too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (chunks.length === 0) {
        resolve({});
        return;
      }
      try {
        resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
      } catch {
        reject(new Error('invalid JSON body'));
      }
    });
    req.on('error', reject);
  });
}

function normalizeEvent(raw) {
  const evt = { timestamp: Date.now() };
  if (typeof raw.actorId === 'string' && raw.actorId.trim()) {
    evt.actorId = raw.actorId.trim();
  }
  if (typeof raw.state === 'string' && raw.state.trim()) {
    const state = raw.state.trim().toLowerCase();
    if (!ALLOWED_STATES.has(state)) {
      throw new Error(`unsupported state "${raw.state}"`);
    }
    evt.state = state;
  }
  if (typeof raw.text === 'string' && raw.text.trim()) {
    evt.text = raw.text.trim().slice(0, 280);
  }
  if (typeof raw.emoji === 'string' && raw.emoji.trim()) {
    evt.emoji = raw.emoji.trim().slice(0, 16);
  }
  if (typeof raw.durationMs === 'number' && Number.isFinite(raw.durationMs)) {
    evt.durationMs = Math.max(500, Math.min(60_000, Math.round(raw.durationMs)));
  }
  if (raw.packet && typeof raw.packet === 'object' && typeof raw.packet.cmd === 'string') {
    evt.packet = raw.packet;
  }
  if (Array.isArray(raw.packets)) {
    const valid = raw.packets.filter(
      (p) => p && typeof p === 'object' && typeof p.cmd === 'string'
    );
    if (valid.length > 0) {
      evt.packets = valid;
    }
  }
  if (!evt.state && !evt.text && !evt.packet && !evt.packets) {
    throw new Error('event must include "state", "text", "packet", and/or "packets"');
  }
  return evt;
}

function broadcast(event) {
  const frame = `data: ${JSON.stringify(event)}\n\n`;
  for (const res of clients) {
    res.write(frame);
  }
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || '/', `http://${HOST}:${PORT}`);

  if (req.method === 'OPTIONS') {
    setCors(res);
    res.writeHead(204);
    res.end();
    return;
  }

  if (req.method === 'GET' && url.pathname === '/health') {
    sendJson(res, 200, { ok: true, clients: clients.size, lastEvent });
    return;
  }

  if (req.method === 'GET' && url.pathname === '/events') {
    setCors(res);
    res.writeHead(200, {
      'Content-Type': 'text/event-stream; charset=utf-8',
      'Cache-Control': 'no-cache',
      Connection: 'keep-alive',
    });
    res.write(': connected\n\n');
    if (lastEvent) {
      res.write(`data: ${JSON.stringify(lastEvent)}\n\n`);
    }
    clients.add(res);
    req.on('close', () => {
      clients.delete(res);
    });
    return;
  }

  if (req.method === 'POST' && url.pathname === '/event') {
    try {
      const body = await readJsonBody(req);
      const event = normalizeEvent(body);
      lastEvent = event;
      broadcast(event);
      sendJson(res, 200, { ok: true, delivered: clients.size, event });
    } catch (err) {
      sendJson(res, 400, { ok: false, error: err instanceof Error ? err.message : String(err) });
    }
    return;
  }

  sendJson(res, 404, { ok: false, error: 'not found' });
});

const keepalive = setInterval(() => {
  for (const res of clients) {
    res.write(': keepalive\n\n');
  }
}, 15_000);
keepalive.unref();

server.listen(PORT, HOST, () => {
  console.log(`[voxlet-pet-bridge] listening on http://${HOST}:${PORT}`);
  console.log(`  POST /event   -> { actorId?, state?, text?, emoji?, durationMs?, packet?, packets? }`);
  console.log(`  GET  /events  -> SSE stream`);
  console.log(`  GET  /health  -> status JSON`);
});

for (const sig of ['SIGINT', 'SIGTERM']) {
  process.on(sig, () => {
    clearInterval(keepalive);
    for (const res of clients) {
      res.end();
    }
    server.close(() => process.exit(0));
  });
}
