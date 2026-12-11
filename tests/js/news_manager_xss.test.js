'use strict';
// Unit tests: XSS / URL sanitization of NewsManager (static/js/dashboard.js)
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

function loadNewsManager(docOverrides = {}) {
  const src = fs.readFileSync(path.join(__dirname, '../../static/js/dashboard.js'), 'utf8');
  const noop = () => {};
  const window = { location: { origin: 'http://localhost:3000' } };
  const document = { addEventListener: noop, getElementById: () => null, ...docOverrides, querySelector: () => null, querySelectorAll: () => [] };
  const ctx = vm.createContext({ window, document, console, URL, setTimeout, setInterval: noop, clearInterval: noop, localStorage: { getItem: () => null, setItem: noop } });
  vm.runInContext(src + '\n;this.__NM = NewsManager;', ctx);
  return ctx.__NM;
}

const NM = loadNewsManager();
const PAYLOADS = ['<script>alert(1)</script>', '"><img src=x onerror=alert(1)>', "' onclick='alert(1)", 'a&b'];

test('sanitizeUrl rejects dangerous schemes and malformed input', () => {
  for (const u of ['javascript:alert(1)', 'JaVaScRiPt:alert(1)', 'data:text/html,<script>alert(1)</script>', 'vbscript:msgbox(1)', 'http://', '', null, undefined]) {
    assert.equal(NM.sanitizeUrl(u), '#', String(u));
  }
});

test('sanitizeUrl accepts http and https', () => {
  assert.equal(NM.sanitizeUrl('https://example.com/a?b=1'), 'https://example.com/a?b=1');
  assert.equal(NM.sanitizeUrl('http://example.com/'), 'http://example.com/');
});

test('escapeHtml neutralises special characters', () => {
  assert.equal(NM.escapeHtml(`<script>"'&</script>`), '&lt;script&gt;&quot;&#39;&amp;&lt;/script&gt;');
  assert.equal(NM.escapeHtml(null), '');
  assert.equal(NM.escapeHtml(42), '42');
});

test('renderNewsCard escapes title, description, source, tags, score and url', () => {
  const p = PAYLOADS[1];
  const html = NM.renderNewsCard({
    title: p, description: p, source: p, tags: [p], score: p,
    url: 'javascript:alert(1)', published: new Date().toISOString(), published_at: new Date().toISOString(),
  });
  assert.ok(!html.includes('<script'), 'no raw script tag');
  assert.ok(!html.includes('<img'), 'no raw img tag');
  assert.ok(!html.includes('javascript:'), 'no javascript: url');
  assert.ok(html.includes('&lt;img'));
});

test('renderError escapes the message', () => {
  const el = { innerHTML: '' };
  const NM2 = loadNewsManager({ getElementById: () => el });
  NM2.renderError(PAYLOADS[0]);
  assert.ok(!el.innerHTML.includes('<script>'));
  assert.ok(el.innerHTML.includes('&lt;script&gt;'));
});

test('malicious source cannot break out of the onclick attribute', () => {
  const safe = NM.escapeHtml("' onclick='alert(1)");
  assert.ok(!safe.includes("'"));
  assert.equal(`onclick="filterNews('${safe}')"`, `onclick="filterNews('&#39; onclick=&#39;alert(1)')"`);
});
