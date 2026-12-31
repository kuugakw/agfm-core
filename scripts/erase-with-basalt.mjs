#!/usr/bin/env node
// Host-side coordinated erasure across Core's persistent store and one Basalt engine.
// This is deliberately an adapter, not part of Core: Core cannot know which model engine held a prompt.

import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

const args = process.argv.slice(2);
const options = {};
for (let index = 0; index < args.length; index += 1) {
  const arg = args[index];
  if (arg === '--help' || arg === '-h') options.help = true;
  else if (arg === '--i-own-engine') options.iOwnEngine = true;
  else if (arg === '--reload') options.reload = true;
  else if (arg.startsWith('--')) {
    const equals = arg.indexOf('=');
    if (equals > 0) options[arg.slice(2, equals)] = arg.slice(equals + 1);
    else {
      if (index + 1 >= args.length) throw new Error(`${arg} 缺少值`);
      options[arg.slice(2)] = args[++index];
    }
  } else throw new Error(`未知参数: ${arg}`);
}
const knownOptions = new Set([
  'help', 'iOwnEngine', 'reload', 'workspace', 'doc-id', 'basalt-base', 'model', 'agfm', 'out', 'timeout-ms',
]);
for (const key of Object.keys(options)) {
  if (!knownOptions.has(key)) throw new Error(`未知选项: --${key}`);
}
if ('reload' in options && options.reload !== true) throw new Error('--reload 是无值开关');
if ('help' in options && options.help !== true) throw new Error('--help 不接受值');

if (options.help) {
  console.log([
    '用法: node scripts/erase-with-basalt.mjs --workspace DIR --doc-id ID --i-own-engine [选项]',
    '',
    '调用方必须已经暂停所有会访问该引擎的请求，并以 --i-own-engine 确认自己拥有该引擎。',
    '顺序：确认单个 loaded 模型 → Core erase → Basalt 清 parked cache → unload → 默认保持 unloaded；--reload 再加载全新引擎。',
    '',
    '选项:',
    '  --basalt-base URL   默认 http://127.0.0.1:8080',
    '  --model NAME        默认使用状态中唯一 loaded 模型',
    '  --agfm PATH         默认 target/debug/agfm(.exe)',
    '  --reload            卸载后重新加载模型，供暂停队列恢复使用',
    '  --out FILE          同时写 JSON 报告',
    '  --timeout-ms N      单次 HTTP 超时，默认 120000',
  ].join('\n'));
  process.exit(0);
}

const workspace = options.workspace ? path.resolve(options.workspace) : null;
const docId = options['doc-id'];
if (!workspace || !docId) throw new Error('需要 --workspace 与 --doc-id');
if (!options.iOwnEngine) throw new Error('拒绝执行：调用方必须暂停引擎流量并用 --i-own-engine 确认独占所有权');
const base = (options['basalt-base'] ?? 'http://127.0.0.1:8080').replace(/\/+$/, '');
const timeoutMs = Number(options['timeout-ms'] ?? 120000);
if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) throw new Error('--timeout-ms 必须为正数');
const agfm = path.resolve(options.agfm ?? (process.platform === 'win32' ? 'target/debug/agfm.exe' : 'target/debug/agfm'));
const report = {
  schema: 'agfm-host-engine-erase-v1',
  startedAt: new Date().toISOString(),
  hostAssumptions: {
    callerStoppedAllEngineTraffic: true,
    callerConfirmedExclusiveOwnership: true,
    noCrossResourceTransaction: 'Core 持久化擦除与引擎内存清理不是一个原子事务；调用方必须持闸，失败时保持暂停再重试或重启。',
  },
  core: null,
  engine: {
    provider: 'basalt',
    base,
    model: null,
    modelMetadataBefore: null,
    modelMetadataAfter: null,
    modelCreatedIsStaticMetadata: true,
    clearResponse: null,
    unloadResponse: null,
    reloadResponse: null,
    statusAfter: null,
    clearConfirmed: false,
    unloadConfirmed: false,
    reloadConfirmed: null,
    clearAloneDoesNotPurgeActiveSlot: true,
  },
  verifiedHostClean: false,
  caveats: [
    '只验证这次调用的 Core workspace 与此 Basalt endpoint；其它副本、其它模型服务、外部备份、系统日志、trace 仍需各自治理。',
    'loaded=false 与重新 loaded=true 是 Basalt 控制面确认；models[].created 重载后不变，不能当作新引擎 ID。这不是对显存、交换页或硬件做过取证清零。',
    'clear 只清 parked conversation cache；卸载才丢弃活动 slot 的 KV 与实时对话 checkpoints。',
  ],
};

async function http(route, method = 'GET', body = undefined) {
  const response = await fetch(`${base}${route}`, {
    method,
    headers: body === undefined ? undefined : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs),
  });
  const text = await response.text();
  let json = null;
  try { json = JSON.parse(text); } catch { /* preserve raw below */ }
  return { status: response.status, json, text };
}

function loadedModels(status) {
  return (status.json?.models ?? []).filter(model => model.status?.value === 'loaded');
}

function modelMetadata(status, model) {
  const found = (status.json?.models ?? []).find(entry => entry.id === model);
  return found
    ? { id: found.id, created: found.created ?? null, status: found.status?.value ?? null }
    : null;
}

async function main() {
  const before = await http('/v1/status');
  report.engine.statusBefore = before;
  if (before.status !== 200 || !before.json) throw new Error(`无法读取 Basalt 状态: HTTP ${before.status}`);
  const loaded = loadedModels(before);
  if (loaded.length !== 1) {
    throw new Error(`此宿主适配器只接管恰好一个 loaded 模型；当前 ${loaded.length} 个。未执行任何擦除。`);
  }
  const model = options.model ?? loaded[0].id;
  if (loaded[0].id !== model) throw new Error(`指定模型 ${model} 不是唯一 loaded 模型 ${loaded[0].id}`);
  if (before.json.models.some(entry => !['loaded', 'unloaded'].includes(entry.status?.value))) {
    throw new Error('存在 loading/transition 中或未知状态的模型；未执行任何擦除');
  }
  report.engine.model = model;
  report.engine.modelMetadataBefore = modelMetadata(before, model);

  const erased = spawnSync(agfm, ['-w', workspace, '--json', 'erase', docId], {
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  });
  let core = null;
  try { core = JSON.parse(erased.stdout); } catch { /* reported below */ }
  report.core = { exitCode: erased.status, report: core, stderr: erased.stderr.trim() };
  if (!core || ![0, 3].includes(erased.status)) throw new Error(`Core erase 未给出可解释报告: exit=${erased.status}`);

  const cleared = await http('/v1/cache/clear', 'POST', {});
  report.engine.clearResponse = cleared;
  const rows = cleared.json?.models ?? [];
  if (cleared.status !== 200 || cleared.json?.status !== 'ok'
      || rows.length === 0 || rows.some(row => row.status !== 'ok')) {
    throw new Error(`Basalt cache clear 未全部确认: HTTP ${cleared.status}`);
  }
  report.engine.clearConfirmed = true;

  const unloaded = await http('/v1/unload', 'POST', { model });
  report.engine.unloadResponse = unloaded;
  if (unloaded.status !== 200 || unloaded.json?.status !== 'unloaded') {
    throw new Error(`Basalt unload 未确认: HTTP ${unloaded.status}`);
  }
  const afterUnload = await http('/v1/status');
  report.engine.statusAfterUnload = afterUnload;
  if (afterUnload.status !== 200 || afterUnload.json?.loaded === true
      || loadedModels(afterUnload).length !== 0) {
    throw new Error('Basalt unload 返回成功但状态仍 loaded；未确认旧 KV 释放');
  }
  report.engine.unloadConfirmed = true;

  if (options.reload) {
    const reloaded = await http('/v1/load', 'POST', { model });
    report.engine.reloadResponse = reloaded;
    if (reloaded.status !== 200 || reloaded.json?.status !== 'loaded') {
      throw new Error(`Basalt reload 未确认: HTTP ${reloaded.status}`);
    }
    const after = await http('/v1/status');
    report.engine.statusAfter = after;
    if (after.status !== 200 || after.json?.loaded !== true || loadedModels(after).length !== 1) {
      throw new Error('Basalt reload 返回成功但健康状态不是唯一 loaded 模型');
    }
    report.engine.modelMetadataAfter = modelMetadata(after, model);
    report.engine.reloadConfirmed = true;
  } else {
    report.engine.statusAfter = afterUnload;
  }

  report.verifiedHostClean = erased.status === 0 && core.verified_clean === true
    && report.engine.clearConfirmed && report.engine.unloadConfirmed
    && (options.reload ? report.engine.reloadConfirmed === true : true);
  report.finishedAt = new Date().toISOString();
  const output = `${JSON.stringify(report, null, 2)}\n`;
  if (options.out) {
    fs.mkdirSync(path.dirname(path.resolve(options.out)), { recursive: true });
    fs.writeFileSync(path.resolve(options.out), output);
  }
  process.stdout.write(output);
  process.exitCode = report.verifiedHostClean ? 0 : 3;
}

try {
  await main();
} catch (error) {
  report.error = error instanceof Error ? error.message : String(error);
  report.finishedAt = new Date().toISOString();
  const output = `${JSON.stringify(report, null, 2)}\n`;
  if (options.out) {
    fs.mkdirSync(path.dirname(path.resolve(options.out)), { recursive: true });
    fs.writeFileSync(path.resolve(options.out), output);
  }
  process.stdout.write(output);
  process.exitCode = 2;
}
