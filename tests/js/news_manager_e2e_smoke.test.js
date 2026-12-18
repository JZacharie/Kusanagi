'use strict';
// E2E UI smoke test for NewsManager (static/js/dashboard.js) — Issue #210
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

function loadNewsManagerWithConsoleCapture() {
  const src = fs.readFileSync(path.join(__dirname, '../../static/js/dashboard.js'), 'utf8');
  const consoleErrors = [];
  const noop = () => {};
  const fakeConsole = {
    log: noop,
    warn: noop,
    info: noop,
    error: (...args) => consoleErrors.push(args.map(String).join(' ')),
  };
  const window = { location: { origin: 'http://localhost:8080' } };
  const document = {
    addEventListener: noop,
    getElementById: () => null,
    querySelector: () => null,
    querySelectorAll: () => [],
  };
  const ctx = vm.createContext({
    window,
    document,
    console: fakeConsole,
    URL,
    setTimeout,
    setInterval: noop,
    clearInterval: noop,
    localStorage: { getItem: () => null, setItem: noop },
  });
  vm.runInContext(src + '\n;this.__NM = NewsManager;', ctx);
  return { NM: ctx.__NM, consoleErrors };
}

test('NewsManager renders live /api/news payload without console errors or unexpected href="#"', () => {
  const { NM, consoleErrors } = loadNewsManagerWithConsoleCapture();

  const sampleApiNews = [
    {
      title: 'Ask HN: Best Rust observability patterns in 2026?',
      description: 'Looking for production setups with OpenTelemetry.',
      source: 'hackernews',
      url: 'https://news.ycombinator.com/item?id=42000102',
      tags: ['rust', 'otel'],
      score: 88,
      published: '2026-12-16T05:00:00Z',
    },
    {
      title: "L'IA souveraine sur Kubernetes en 2026",
      description: 'Retour d’expérience sur Ollama et Llama 3.',
      source: 'korben',
      url: 'https://korben.info/ia-souveraine-kubernetes.html',
      tags: ['ia', 'k8s'],
      score: 42,
      published: '2026-12-16T04:30:00Z',
    },
    {
      title: 'CNCF Cloud Native Security Whitepaper',
      description: 'Updated guidance for Kubernetes clusters.',
      source: 'cncf',
      url: 'https://www.cncf.io/blog/security-whitepaper',
      tags: ['security'],
      score: 55,
      published: '2026-12-16T03:00:00Z',
    },
  ];

  for (const item of sampleApiNews) {
    const html = NM.renderNewsCard(item);
    assert.ok(html.includes(item.url), `Expected rendered card to include ${item.url}`);
    assert.ok(!html.includes('href="#"'), `Unexpected href="#" in rendered card for ${item.title}`);
  }

  assert.equal(consoleErrors.length, 0, `Expected 0 console errors, got: ${consoleErrors.join('; ')}`);
});
