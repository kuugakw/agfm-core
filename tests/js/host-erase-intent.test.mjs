import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

import { defaultStateFile, executeErase, parseCli } from '../../scripts/erase-with-basalt.mjs';

const cleanCore = () => ({
  exitCode: 0,
  report: { doc_id: 'erase-doc', doc_removed: true, residual_files: [], verified_clean: true },
  stderr: '',
});

class MockBasalt {
  constructor() {
    this.loaded = true;
    this.loading = false;
    this.multipleLoaded = false;
    this.failClear = false;
    this.failReload = false;
    this.loseUnloadResponse = false;
    this.loseLoadResponse = false;
    this.calls = { clear: 0, unload: 0, load: 0, status: 0 };
    this.server = http.createServer((request, response) => {
      if (request.url === '/v1/status') {
        this.calls.status += 1;
        const models = this.multipleLoaded
          ? ['qwen4', 'other'].map(id => ({ id, created: 100, status: { value: 'loaded' } }))
          : [{ id: 'qwen4', created: 100, status: { value: this.loaded ? 'loaded' : 'unloaded' } }];
        this.send(response, 200, { loaded: this.loaded, loading: this.loading, models });
      } else if (request.url === '/v1/cache/clear' && request.method === 'POST') {
        this.calls.clear += 1;
        if (this.failClear) this.send(response, 503, { error: { message: 'injected clear failure' } });
        else this.send(response, 200, {
          status: 'ok', conversations: 1, ram_mib: 10, disk_conversations: 0, disk_mib: 0,
          models: [{ model: 'qwen4', status: 'ok' }],
        });
      } else if (request.url === '/v1/unload' && request.method === 'POST') {
        this.calls.unload += 1;
        this.loaded = false;
        if (this.loseUnloadResponse) this.send(response, 503, { error: { message: 'injected lost unload reply' } });
        else this.send(response, 200, { status: 'unloaded', loaded: false });
      } else if (request.url === '/v1/load' && request.method === 'POST') {
        this.calls.load += 1;
        if (this.failReload) {
          this.send(response, 503, { error: { message: 'injected reload failure' } });
          return;
        }
        this.loaded = true;
        if (this.loseLoadResponse) this.send(response, 503, { error: { message: 'injected lost load reply' } });
        else this.send(response, 200, { status: 'loaded', loaded: true });
      } else {
        this.send(response, 404, { error: { message: 'unknown mock route' } });
      }
    });
  }

  send(response, status, body) {
    response.writeHead(status, { 'content-type': 'application/json' });
    response.end(JSON.stringify(body));
  }

  async start() {
    await new Promise(resolve => this.server.listen(0, '127.0.0.1', resolve));
    this.base = `http://127.0.0.1:${this.server.address().port}`;
  }

  async close() {
    await new Promise(resolve => this.server.close(resolve));
  }
}

async function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'agfm-host-erase-test-'));
  const engine = new MockBasalt();
  await engine.start();
  t.after(async () => {
    await engine.close();
    fs.rmSync(root, { recursive: true, force: true });
  });
  const options = {
    workspace: path.join(root, 'workspace'),
    docId: 'erase-doc',
    stateFile: path.join(root, 'intent.json'),
    iOwnEngine: true,
    reload: true,
    model: 'qwen4',
    'basalt-base': engine.base,
    'timeout-ms': '5000',
    agfm: 'unused-by-fake-core',
  };
  const guard = () => executeErase({ guard: true, stateFile: options.stateFile });
  return { root, engine, options, guard };
}

test('durable intent gates traffic, resumes an unload with a lost reply, and survives reload failure', async t => {
  const { engine, options, guard } = await fixture(t);
  const initialized = await executeErase({ initGuard: true, stateFile: options.stateFile });
  assert.equal(initialized.exitCode, 0);
  assert.equal((await guard()).exitCode, 0, 'no intent means traffic is allowed');
  engine.loseUnloadResponse = true;
  engine.failReload = true;
  let coreCalls = 0;
  const hook = { coreErase: () => { coreCalls += 1; return cleanCore(); } };

  const first = await executeErase(options, hook);
  assert.equal(first.exitCode, 2);
  assert.equal(first.report.phase, 'cache_cleared');
  assert.equal(first.report.state.pending, true);
  assert.match(first.report.error, /unload/);
  assert.equal((await guard()).exitCode, 2, 'lost unload acknowledgement must block traffic');
  assert.equal(JSON.parse(fs.readFileSync(options.stateFile, 'utf8')).phase, 'cache_cleared');

  const blockedDuplicate = await executeErase(options, hook);
  assert.equal(blockedDuplicate.exitCode, 2);
  assert.match(blockedDuplicate.report.error, /已有未完成擦除/);
  assert.equal(coreCalls, 1, 'a pending intent cannot be overwritten by another erase');

  const failedReload = await executeErase({ resume: true, stateFile: options.stateFile }, hook);
  assert.equal(failedReload.exitCode, 2);
  assert.equal(failedReload.report.phase, 'unloaded');
  assert.equal(failedReload.report.engine.recoveredAlreadyUnloaded, true);
  assert.equal(failedReload.report.engine.unloadConfirmed, true);
  assert.equal(failedReload.report.engine.reloadConfirmed, false);
  assert.equal((await guard()).exitCode, 2, 'failed reload keeps the gate closed');

  engine.failReload = false;
  const done = await executeErase({ resume: true, stateFile: options.stateFile }, hook);
  assert.equal(done.exitCode, 0);
  assert.equal(done.report.verifiedHostClean, true);
  assert.equal(done.report.resumed, true);
  assert.equal(done.report.engine.unloadConfirmed, true, 'unload confirmation came from durable earlier phase');
  assert.equal(done.report.engine.reloadConfirmed, true);
  assert.equal(done.report.stateCleared, true);
  const marker = JSON.parse(fs.readFileSync(options.stateFile, 'utf8'));
  assert.equal(marker.phase, 'completed');
  assert.equal(marker.docId, '');
  assert.equal(marker.attemptId === done.report.attemptId, false, 'completed marker is not a pending intent');
  assert.equal(coreCalls, 1, 'a durably acknowledged Core erase is not repeated');
  assert.deepEqual(engine.calls, { clear: 1, unload: 1, load: 2, status: 7 });
  assert.equal((await guard()).exitCode, 0);
});

test('a reload that succeeded before its response was lost is reconciled without loading twice', async t => {
  const { engine, options, guard } = await fixture(t);
  engine.loseLoadResponse = true;
  const first = await executeErase(options, { coreErase: cleanCore });
  assert.equal(first.exitCode, 2);
  assert.equal(first.report.phase, 'unloaded');
  assert.equal(first.report.engine.unloadConfirmed, true);
  assert.equal((await guard()).exitCode, 2);

  engine.loseLoadResponse = false;
  const done = await executeErase({ resume: true, stateFile: options.stateFile }, { coreErase: cleanCore });
  assert.equal(done.exitCode, 0);
  assert.equal(done.report.engine.recoveredAlreadyReloaded, true);
  assert.equal(done.report.engine.reloadConfirmed, true);
  assert.equal(engine.loaded, true);
  assert.equal(engine.calls.load, 1);
  assert.equal(engine.calls.unload, 1);
  assert.equal(JSON.parse(fs.readFileSync(options.stateFile, 'utf8')).phase, 'completed');
});

test('clear failure leaves a pending intent and retries only from the last acknowledged phase', async t => {
  const { engine, options, guard } = await fixture(t);
  engine.failClear = true;
  let coreCalls = 0;
  const hook = { coreErase: () => { coreCalls += 1; return cleanCore(); } };
  const first = await executeErase(options, hook);
  assert.equal(first.exitCode, 2);
  assert.equal(first.report.phase, 'core_erased');
  assert.equal((await guard()).exitCode, 2);
  assert.equal(engine.calls.unload, 0);
  assert.equal(engine.loaded, true, 'the old engine is not reported clean or silently left unguarded');

  engine.failClear = false;
  const done = await executeErase({ resume: true, stateFile: options.stateFile }, hook);
  assert.equal(done.exitCode, 0);
  assert.equal(coreCalls, 1);
  assert.equal(engine.calls.clear, 2);
  assert.equal(engine.calls.unload, 1);
  assert.equal(done.report.engine.clearConfirmed, true);
});

test('Core failure retries safely from prepared; residual Core files keep overall verification false', async t => {
  const { engine, options, guard } = await fixture(t);
  let calls = 0;
  const failThenResidual = {
    coreErase: () => {
      calls += 1;
      if (calls === 1) return { exitCode: 1, report: null, stderr: 'injected Core failure' };
      return {
        exitCode: 3,
        report: { doc_id: 'erase-doc', doc_removed: true, residual_files: ['external.json'], verified_clean: false },
        stderr: '',
      };
    },
  };
  const failed = await executeErase(options, failThenResidual);
  assert.equal(failed.exitCode, 2);
  assert.equal(failed.report.phase, 'prepared');
  assert.equal(engine.calls.clear + engine.calls.unload + engine.calls.load, 0);
  assert.equal((await guard()).exitCode, 2);

  const residual = await executeErase({ resume: true, stateFile: options.stateFile }, failThenResidual);
  assert.equal(residual.exitCode, 3);
  assert.equal(residual.report.verifiedHostClean, false);
  assert.equal(residual.report.phase, 'unloaded');
  assert.equal(residual.report.engine.reloadConfirmed, true);
  assert.equal(residual.report.stateCleared, true);
  assert.equal(calls, 2);
  assert.equal(engine.loaded, true);
  assert.equal(
    JSON.parse(fs.readFileSync(options.stateFile, 'utf8')).phase,
    'completed',
    'engine purge finished; Core residual remains a separate verdict',
  );
});

test('guard fails closed on uninitialized, corrupt, and unknown-phase state', async t => {
  const { engine, options } = await fixture(t);
  const uninitialized = await executeErase({ guard: true, stateFile: options.stateFile });
  assert.equal(uninitialized.exitCode, 2);
  assert.equal(uninitialized.report.guard.allowTraffic, false);
  assert.equal(uninitialized.report.guard.reason, 'guard_uninitialized');
  const uninitializedStatus = await executeErase({ status: true, stateFile: options.stateFile });
  assert.equal(uninitializedStatus.exitCode, 0);
  assert.equal(uninitializedStatus.report.guard.allowTraffic, false);
  assert.equal((await executeErase({ initGuard: true, stateFile: options.stateFile })).exitCode, 0);
  assert.equal((await executeErase({ guard: true, stateFile: options.stateFile })).exitCode, 0);

  fs.writeFileSync(options.stateFile, '{broken', 'utf8');
  const corrupt = await executeErase({ guard: true, stateFile: options.stateFile });
  assert.equal(corrupt.exitCode, 2);
  assert.equal(corrupt.report.guard.allowTraffic, false);
  assert.equal(corrupt.report.guard.reason, 'state_unreadable');
  assert.equal((await executeErase({ status: true, stateFile: options.stateFile })).exitCode, 2);
  assert.equal((await executeErase({ resume: true, stateFile: options.stateFile })).exitCode, 2);

  fs.writeFileSync(options.stateFile, JSON.stringify({
    schema: 'agfm-host-engine-erase-intent-v1', attemptId: 'x', workspace: '/tmp/w', docId: 'd',
    base: engine.base, model: 'qwen4', agfm: '/tmp/fake', timeoutMs: 1000, reloadRequested: true,
    phase: 'looks_finished', completedSteps: [],
  }), 'utf8');
  const unknown = await executeErase({ guard: true, stateFile: options.stateFile });
  assert.equal(unknown.exitCode, 2);
  assert.equal(unknown.report.guard.allowTraffic, false);
  assert.equal(engine.calls.clear + engine.calls.unload + engine.calls.load, 0);
});

test('erase refuses missing ownership acknowledgement or multiple loaded models before writing intent', async t => {
  const { engine, options, root } = await fixture(t);
  await assert.rejects(
    executeErase({ ...options, iOwnEngine: false }, { coreErase: cleanCore }),
    /i-own-engine|独占/,
  );
  assert.equal(fs.existsSync(options.stateFile), false);
  engine.multipleLoaded = true;
  await assert.rejects(
    executeErase(options, { coreErase: cleanCore }),
    /恰好一个 loaded 模型/,
  );
  assert.equal(fs.existsSync(options.stateFile), false);
  assert.equal(engine.calls.clear + engine.calls.unload + engine.calls.load, 0);
  assert.equal(
    defaultStateFile(options.workspace),
    `${path.resolve(options.workspace)}.agfm-host-erase.json`,
  );
  assert.ok(defaultStateFile(options.workspace).startsWith(root));
});

test('CLI --state-file drives guard exit codes and emits parseable fail-closed JSON', async t => {
  const { options } = await fixture(t);
  const script = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../scripts/erase-with-basalt.mjs');
  const runGuard = () => spawnSync(process.execPath, [script, '--guard', '--state-file', options.stateFile], {
    encoding: 'utf8',
  });
  const missing = runGuard();
  assert.equal(missing.status, 2, missing.stderr);
  assert.deepEqual(
    JSON.parse(missing.stdout).guard,
    { allowTraffic: false, reason: 'guard_uninitialized' },
  );

  const initialized = spawnSync(
    process.execPath,
    [script, '--init-guard', '--state-file', options.stateFile],
    { encoding: 'utf8' },
  );
  assert.equal(initialized.status, 0, initialized.stderr);
  assert.equal(JSON.parse(initialized.stdout).initialized, true);
  assert.equal(runGuard().status, 0);

  // Missing initialization evidence is not treated as permission even if the
  // last state was completed and later deleted.
  fs.unlinkSync(options.stateFile);
  const lost = runGuard();
  assert.equal(lost.status, 2);
  assert.equal(JSON.parse(lost.stdout).guard.reason, 'guard_uninitialized');

  fs.writeFileSync(options.stateFile, '{broken', 'utf8');
  const corrupt = runGuard();
  assert.equal(corrupt.status, 2);
  const report = JSON.parse(corrupt.stdout);
  assert.equal(report.guard.allowTraffic, false);
  assert.equal(report.guard.reason, 'state_unreadable');
});

test('explicit initialization is idempotent and never overwrites a pending erase', async t => {
  const { engine, options, guard } = await fixture(t);
  const first = await executeErase({ initGuard: true, stateFile: options.stateFile });
  assert.equal(first.exitCode, 0);
  assert.equal(first.report.alreadyInitialized, false);
  assert.equal(first.report.initialized, true);
  assert.equal(first.report.guard.allowTraffic, true);
  const idleBytes = fs.readFileSync(options.stateFile, 'utf8');
  const again = await executeErase({ initGuard: true, stateFile: options.stateFile });
  assert.equal(again.exitCode, 0);
  assert.equal(again.report.alreadyInitialized, true);
  assert.equal(fs.readFileSync(options.stateFile, 'utf8'), idleBytes);

  engine.failClear = true;
  const pending = await executeErase(options, { coreErase: cleanCore });
  assert.equal(pending.exitCode, 2);
  const pendingBytes = fs.readFileSync(options.stateFile, 'utf8');
  const refused = await executeErase({ initGuard: true, stateFile: options.stateFile });
  assert.equal(refused.exitCode, 2);
  assert.equal(refused.report.guard.allowTraffic, false);
  assert.match(refused.report.error, /拒绝用初始化覆盖 pending/);
  assert.equal(fs.readFileSync(options.stateFile, 'utf8'), pendingBytes);
  assert.equal((await guard()).exitCode, 2);
});

test('CLI aliases preserve hyphenated doc-id, state-file, and timeout options', () => {
  const parsed = parseCli([
    '--workspace', 'ws', '--doc-id', 'secret-doc', '--i-own-engine', '--reload',
    '--state-file', 'intent.json', '--timeout-ms', '1234',
  ]);
  assert.equal(parsed.docId, 'secret-doc');
  assert.equal(parsed.stateFile, 'intent.json');
  assert.equal(parsed['timeout-ms'], '1234');
  assert.equal(parsed.iOwnEngine, true);
  assert.equal(parsed.reload, true);
  assert.equal(parseCli(['--init-guard']).initGuard, true);
  assert.throws(() => parseCli(['--init-guard=false']), /未知选项|不接受值/);
  assert.throws(() => parseCli(['--relaod', 'true']), /未知选项/);
  assert.throws(() => parseCli(['--reload=false']), /不接受值|未知选项/);
});
