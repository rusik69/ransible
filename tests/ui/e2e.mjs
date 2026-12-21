// Playwright end-to-end test for ransible serve: login, job streaming/detail with
// "Hosts & tasks" event drill-down, and the workflow visual graph editor.
import { chromium } from '@playwright/test';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';

const root = path.resolve(new URL('../..', import.meta.url).pathname);
const bin = process.env.RANSIBLE || path.join(root, 'target/debug/ransible');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'ransible-e2e-'));
const proj = path.join(tmp, 'proj');
fs.mkdirSync(proj, { recursive: true });
fs.writeFileSync(path.join(proj, 'site.yml'), '- hosts: all\n  gather_facts: no\n  tasks:\n    - debug: msg=e2e-hi\n');
fs.writeFileSync(path.join(tmp, 'pw'), 'e2e-pass-123\n');
const port = await new Promise((resolve) => {
  const s = net.createServer();
  s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => resolve(p)); });
});
const base = `http://127.0.0.1:${port}`;
const srv = spawn(bin, ['serve', '--listen', `127.0.0.1:${port}`, '--data-dir', path.join(tmp, 'data'),
  '--admin-password-file', path.join(tmp, 'pw')], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(fn, ms = 20000) {
  const end = Date.now() + ms;
  for (;;) {
    try { const v = await fn(); if (v) return v; } catch (e) {}
    if (Date.now() > end) throw new Error('timeout');
    await sleep(200);
  }
}
let browser;
try {
  await waitFor(async () => (await fetch(base + '/api/v2/ping/')).ok);
  const api = async (p, method = 'GET', body, token) => {
    const r = await fetch(base + '/api/v2' + p, { method, headers: { 'Content-Type': 'application/json',
      ...(token ? { Authorization: 'Bearer ' + token } : {}) }, body: body && JSON.stringify(body) });
    if (!r.ok) throw new Error(`${method} ${p}: ${r.status} ${await r.text()}`);
    return r.status === 204 ? null : r.json();
  };
  const login = await api('/auth/login/', 'POST', { username: 'admin', password: 'e2e-pass-123' });
  const token = login.token;
  const project = await api('/projects/', 'POST', { name: 'e2e-project', local_path: proj }, token);
  const inv = await api('/inventories/', 'POST', { name: 'e2e-inv', content: 'localhost ansible_connection=local\n' }, token);
  const tpl = await api('/job_templates/', 'POST', { name: 'e2e-template', project_id: project.id, playbook: 'site.yml', inventory_id: inv.id }, token);
  const job = await api(`/job_templates/${tpl.id}/launch/`, 'POST', {}, token);
  await waitFor(async () => { const j = await api(`/jobs/${job.id}/`, 'GET', undefined, token); return j.status === 'successful'; });
  const wf = await api('/workflow_templates/', 'POST', { name: 'e2e-workflow' }, token);
  await api(`/workflow_templates/${wf.id}/graph/`, 'PUT', { nodes: [
    { key: 'first', label: 'first', kind: 'job', template_id: tpl.id },
    { key: 'last', label: 'last', kind: 'job', template_id: tpl.id },
  ], edges: [{ from: 'first', to: 'last', kind: 'success' }] }, token);

  browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(String(e)));
  await page.goto(base + '/');
  await page.getByPlaceholder('Username').fill('admin').catch(async () => {
    await page.locator('input[type=text]').fill('admin');
  });
  await page.locator('input[type=password]').fill('e2e-pass-123');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await page.getByText('Dashboard').first().waitFor();

  // Job detail: output + Hosts & tasks event drill-down
  await page.goto(base + `/#/jobs/${job.id}`);
  await page.locator('pre.out').waitFor();
  await page.getByRole('button', { name: 'Hosts & tasks' }).click();
  const hostsPanel = page.locator('.hostview');
  const hostDetails = hostsPanel.locator('details.host').first();
  await hostDetails.getByText('localhost').first().waitFor();
  if (!(await hostDetails.evaluate((el) => el.open))) await hostDetails.locator('summary').first().click();
  const resultDetails = hostDetails.locator('details').first();
  await resultDetails.locator('summary').click();
  await resultDetails.getByText('e2e-hi').first().waitFor();
  if (pageErrors.length) throw new Error('page errors: ' + pageErrors.join('; '));

  // Workflow editor: open existing graph, preview SVG, add a node and save
  await page.goto(base + '/#/workflows');
  await page.getByText('e2e-workflow').first().waitFor();
  await page.locator('tr', { hasText: 'e2e-workflow' }).getByRole('button', { name: 'Edit' }).click();
  await page.locator('svg[aria-label="Workflow graph"]').waitFor();
  await page.getByRole('button', { name: '+ Node' }).click();
  const newNode = page.locator('.modal .row2').last();
  await newNode.locator('select').nth(1).selectOption(String(tpl.id));
  await page.getByRole('button', { name: 'Save' }).click();
  const toast = page.locator('.toast').first();
  await toast.waitFor();
  const toastText = await toast.textContent();
  if (!toastText.includes('Saved')) throw new Error('workflow save toast: ' + toastText);
  const graph = await waitFor(async () => {
    const g = await api(`/workflow_templates/${wf.id}/graph/`, 'GET', undefined, token);
    return g.nodes.length === 3 ? g : null;
  });
  if (graph.nodes.length !== 3) throw new Error('workflow graph did not save new node');
  console.log('Playwright e2e OK (job drill-down + workflow visual editor)');
} finally {
  if (browser) await browser.close();
  srv.kill('SIGTERM');
  fs.rmSync(tmp, { recursive: true, force: true });
}
