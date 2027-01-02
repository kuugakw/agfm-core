#!/usr/bin/env node
// Host-side coordinated erasure across Core's persistent store and one Basalt engine.
// The durable intent is deliberately outside the workspace Core may scrub.

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const STATE_SCHEMA = 'agfm-host-engine-erase-intent-v1';
const PENDING_PHASES = ['prepared', 'core_erased', 'cache_cleared', 'unloaded'];
const FINISHED_PHASE = 'completed';
const PHASES = [...PENDING_PHASES, FINISHED_PHASE];
const KNOWN_OPTIONS = new Set([
  'help', 'iOwnEngine', 'reload', 'resume', 'guard', 'status', 'initGuard', 'workspace', 'doc-id',
  'basalt-base', 'model', 'agfm', 'out', 'timeout-ms', 'state-file',
]);

export function defaultStateFile(workspace) {
  return `${path.resolve(workspace)}.agfm-host-erase.json`;
}

export function parseCli(argv) {
  const options = {};
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--help' || arg === '-h') options.help = true;
    else if (arg === '--i-own-engine') options.iOwnEngine = true;
    else if (arg === '--reload') options.reload = true;
    else if (arg === '--resume') options.resume = true;
    else if (arg === '--guard') options.guard = true;
    else if (arg === '--status') options.status = true;
    else if (arg === '--init-guard') options.initGuard = true;
    else if (arg.startsWith('--')) {
      const equals = arg.indexOf('=');
      if (equals > 0) options[arg.slice(2, equals)] = arg.slice(equals + 1);
      else {
        if (index + 1 >= argv.length) throw new Error(`${arg} 缺少值`);
        options[arg.slice(2)] = argv[++index];
      }
    } else throw new Error(`未知参数: ${arg}`);
  }
  for (const key of Object.keys(options)) {
    if (!KNOWN_OPTIONS.has(key)) throw new Error(`未知选项: --${key}`);
  }
  if (typeof options['state-file'] === 'string') options.stateFile = options['state-file'];
  if (typeof options['doc-id'] === 'string') options.docId = options['doc-id'];
  for (const flag of ['reload', 'resume', 'guard', 'status', 'initGuard', 'iOwnEngine']) {
    if (flag in options && options[flag] !== true) {
      const optionName = flag === 'iOwnEngine' ? 'i-own-engine' : flag === 'initGuard' ? 'init-guard' : flag;
      throw new Error(`--${optionName} 不接受值`);
    }
  }
  return options;
}

function readState(stateFile) {
  let text;
  try { text = fs.readFileSync(stateFile, 'utf8'); }
  catch (error) {
    if (error.code === 'ENOENT') return null;
    throw new Error(`无法读取宿主擦除状态 ${stateFile}: ${error.message}`);
  }
  let state;
  try { state = JSON.parse(text); }
  catch (error) { throw new Error(`宿主擦除状态损坏，拒绝放行: ${error.message}`); }
  if (state?.schema !== STATE_SCHEMA || !PHASES.includes(state.phase)
      || typeof state.attemptId !== 'string' || typeof state.workspace !== 'string'
      || typeof state.docId !== 'string' || typeof state.base !== 'string'
      || typeof state.model !== 'string' || typeof state.agfm !== 'string'
      || typeof state.timeoutMs !== 'number' || state.timeoutMs <= 0
      || typeof state.reloadRequested !== 'boolean'
      || !Array.isArray(state.completedSteps)) {
    throw new Error('宿主擦除状态字段不合法，拒绝放行');
  }
  return state;
}

function persistState(stateFile, state) {
  fs.mkdirSync(path.dirname(stateFile), { recursive: true });
  const temporary = `${stateFile}.${process.pid}.${crypto.randomBytes(6).toString('hex')}.tmp`;
  const fd = fs.openSync(temporary, 'wx');
  try {
    fs.writeFileSync(fd, `${JSON.stringify(state, null, 2)}\n`, 'utf8');
    fs.fsyncSync(fd);
  } finally {
    fs.closeSync(fd);
  }
  fs.renameSync(temporary, stateFile);
  // Windows does not expose directory fsync through Node. The file data is
  // flushed and the rename is atomic; POSIX additionally flushes the directory.
  try {
    const directory = fs.openSync(path.dirname(stateFile), 'r');
    try { fs.fsyncSync(directory); } finally { fs.closeSync(directory); }
  } catch (error) {
    if (!['EISDIR', 'EPERM', 'EACCES', 'EINVAL', 'ENOTSUP'].includes(error.code)) throw error;
  }
}

function isPending(state) {
  return state !== null && state.phase !== FINISHED_PHASE;
}

function stateSummary(stateFile, state) {
  return {
    stateFile,
    initialized: state !== null,
    pending: isPending(state),
    attemptId: state?.attemptId ?? null,
    phase: state?.phase ?? null,
    docId: state?.docId ?? null,
    reloadRequested: state?.reloadRequested ?? null,
    updatedAt: state?.updatedAt ?? null,
    completedAt: state?.completedAt ?? null,
  };
}

function idleState(workspace) {
  const now = new Date().toISOString();
  return {
    schema: STATE_SCHEMA,
    attemptId: `idle-${crypto.randomUUID()}`,
    createdAt: now,
    updatedAt: now,
    completedAt: now,
    workspace,
    docId: '',
    base: '',
    model: '',
    agfm: '',
    timeoutMs: 1,
    reloadRequested: false,
    phase: FINISHED_PHASE,
    completedSteps: [],
  };
}

function newReport() {
  return {
    schema: 'agfm-host-engine-erase-v1',
    startedAt: new Date().toISOString(),
    resumed: false,
    attemptId: null,
    stateFile: null,
    phase: null,
    stateCleared: false,
    hostAssumptions: {
      callerStoppedAllEngineTraffic: true,
      callerConfirmedExclusiveOwnership: true,
      callerChecksGuardBeforeResumingTraffic: true,
      noCrossResourceTransaction: '契约不是原子事务：意图先于 Core erase 落盘；只有显式初始化且无 pending 的状态才允许流量，状态缺失、待处理或损坏都失败关闭。',
    },
    core: null,
    engine: {
      provider: 'basalt',
      base: null,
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
      recoveredAlreadyUnloaded: false,
      recoveredAlreadyReloaded: false,
      clearAloneDoesNotPurgeActiveSlot: true,
    },
    verifiedHostClean: false,
    caveats: [
      '只验证这次调用的 Core workspace 与此 Basalt endpoint；其它副本、其它模型服务、外部备份、系统日志、trace 仍需各自治理。',
      '意图文件在 workspace 外，pending 时保存 doc_id／路径与阶段，不保存秘密正文；成功后只保留不含目标信息的 completed 初始化标记，用于区分“已清理空闲”和“状态丢失”。备份与文件系统历史另属宿主责任。',
      'guard 是宿主流量闸必须调用的检查；它不能阻止绕过闸门的其它客户端，也不能取代调用方的 --i-own-engine 独占前提。',
      'loaded=false 与重新 loaded=true 是 Basalt 控制面确认；models[].created 重载后不变，不能当作新引擎 ID。这不是对显存、交换页或硬件做过取证清零。',
      'clear 只清 parked conversation cache；卸载才丢弃活动 slot 的 KV 与实时对话 checkpoints。',
    ],
  };
}

function loadedModels(status) {
  return (status.json?.models ?? []).filter(model => model.status?.value === 'loaded');
}

function modelMetadata(status, model) {
  const found = (status.json?.models ?? []).find(entry => entry.id === model);
  return found ? { id: found.id, created: found.created ?? null, status: found.status?.value ?? null } : null;
}

async function http(config, route, method = 'GET', body = undefined) {
  const response = await fetch(`${config.base}${route}`, {
    method,
    headers: body === undefined ? undefined : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(config.timeoutMs),
  });
  const text = await response.text();
  let json = null;
  try { json = JSON.parse(text); } catch { /* caller can inspect raw text */ }
  return { status: response.status, json, text };
}

function realCoreErase(config) {
  const erased = spawnSync(config.agfm, ['-w', config.workspace, '--json', 'erase', config.docId], {
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  });
  let report = null;
  try { report = JSON.parse(erased.stdout); } catch { /* validated by caller */ }
  return { exitCode: erased.status, report, stderr: erased.stderr.trim() };
}

function validCoreResult(core) {
  return core?.report && [0, 3].includes(core.exitCode);
}

/**
 * Drive an already-durable intent from its last confirmed phase. Every call
 * that could change an engine is idempotent or reconciled from loaded status.
 */
async function driveIntent(state, stateFile, report, hooks) {
  const config = {
    workspace: state.workspace, docId: state.docId, base: state.base, model: state.model,
    agfm: state.agfm, timeoutMs: state.timeoutMs, reload: state.reloadRequested,
  };
  const now = () => { state.updatedAt = new Date().toISOString(); };
  const advance = (phase, step) => {
  if (!PENDING_PHASES.includes(phase) || PENDING_PHASES.indexOf(phase) <= PENDING_PHASES.indexOf(state.phase)) {
      throw new Error(`无法从阶段 ${state.phase} 推进到 ${phase}`);
    }
    state.phase = phase;
    if (!state.completedSteps.includes(step)) state.completedSteps.push(step);
    now();
    persistState(stateFile, state);
    report.phase = phase;
  };
  report.hostAssumptions.callerConfirmedExclusiveOwnership = true;
  report.engine.base = state.base;
  report.engine.model = state.model;
  report.engine.modelMetadataBefore = state.modelMetadataBefore;
  report.core = state.core;
  // A resumed run must trust only durably acknowledged earlier phases. These
  // step markers are written after the corresponding engine response/status
  // was observed, so they remain valid evidence in a fresh process.
  report.engine.clearConfirmed = state.completedSteps.includes('parked_cache_clear_acknowledged');
  report.engine.unloadConfirmed = state.completedSteps.includes('engine_unload_observed');
  report.engine.reloadConfirmed = state.reloadRequested ? false : null;

  if (state.phase === 'prepared') {
    const core = hooks.coreErase(config);
    report.core = core;
    if (!validCoreResult(core)) throw new Error(`Core erase 未给出可解释报告: exit=${core?.exitCode}`);
    state.core = core;
    advance('core_erased', 'core_erase_report_received');
  }

  if (state.phase === 'core_erased') {
    const cleared = await http(config, '/v1/cache/clear', 'POST', {});
    report.engine.clearResponse = cleared;
    const rows = cleared.json?.models ?? [];
    if (cleared.status !== 200 || cleared.json?.status !== 'ok'
        || rows.length === 0 || rows.some(row => row.status !== 'ok')) {
      throw new Error(`Basalt cache clear 未全部确认: HTTP ${cleared.status}`);
    }
    report.engine.clearConfirmed = true;
    advance('cache_cleared', 'parked_cache_clear_acknowledged');
  }

  if (state.phase === 'cache_cleared') {
    let status = await http(config, '/v1/status');
    if (status.status !== 200 || !status.json) throw new Error(`无法读取 Basalt 状态: HTTP ${status.status}`);
    if (status.json.loading === true) throw new Error('Basalt 正在加载/过渡，保持 guard，稍后 resume');
    let loaded = loadedModels(status);
    if (loaded.length > 1 || (loaded.length === 1 && loaded[0].id !== state.model)) {
      throw new Error('恢复时发现其它 loaded 模型；调用方未持闸或配置已变化，拒绝继续');
    }
    if (loaded.length === 1) {
      const unloaded = await http(config, '/v1/unload', 'POST', { model: state.model });
      report.engine.unloadResponse = unloaded;
      if (unloaded.status !== 200 || unloaded.json?.status !== 'unloaded') {
        throw new Error(`Basalt unload 未确认: HTTP ${unloaded.status}`);
      }
    } else {
      // The unload may have reached the engine before its response was lost.
      report.engine.recoveredAlreadyUnloaded = true;
    }
    status = await http(config, '/v1/status');
    report.engine.statusAfterUnload = status;
    if (status.status !== 200 || status.json?.loaded === true || loadedModels(status).length !== 0) {
      throw new Error('Basalt 未确认旧引擎已卸载；保持 guard');
    }
    report.engine.unloadConfirmed = true;
    advance('unloaded', 'engine_unload_observed');
  }

  if (state.phase === 'unloaded') {
    if (state.reloadRequested) {
      let status = await http(config, '/v1/status');
      if (status.status !== 200 || !status.json) throw new Error(`无法读取 Basalt 状态: HTTP ${status.status}`);
      if (status.json.loading === true) throw new Error('Basalt 正在加载/过渡，保持 guard，稍后 resume');
      let loaded = loadedModels(status);
      if (loaded.length === 0) {
        const reloaded = await http(config, '/v1/load', 'POST', { model: state.model });
        report.engine.reloadResponse = reloaded;
        if (reloaded.status !== 200 || reloaded.json?.status !== 'loaded') {
          throw new Error(`Basalt reload 未确认: HTTP ${reloaded.status}`);
        }
      } else if (loaded.length === 1 && loaded[0].id === state.model) {
        // unloaded was durably observed before this phase, so a loaded model
        // now is either a completed reload whose reply was lost or an explicit
        // operator recovery. Do not reuse any old-engine assumption here.
        report.engine.recoveredAlreadyReloaded = true;
      } else {
        throw new Error('恢复时发现其它 loaded 模型；拒绝把其当作重载完成');
      }
      status = await http(config, '/v1/status');
      report.engine.statusAfter = status;
      if (status.status !== 200 || status.json?.loaded !== true
          || loadedModels(status).length !== 1 || loadedModels(status)[0].id !== state.model) {
        throw new Error('Basalt reload 未确认唯一 loaded 目标模型');
      }
      report.engine.reloadConfirmed = true;
      report.engine.modelMetadataAfter = modelMetadata(status, state.model);
    } else {
      report.engine.statusAfter = report.engine.statusAfterUnload
        ?? await http(config, '/v1/status');
    }
  }
  report.phase = 'unloaded';
  report.finishedAt = new Date().toISOString();
  report.verifiedHostClean = report.core?.exitCode === 0 && report.core?.report?.verified_clean === true
    && report.engine.clearConfirmed && report.engine.unloadConfirmed
    && (!state.reloadRequested || report.engine.reloadConfirmed === true);
}

function finish(report, code) {
  if (!report.finishedAt) report.finishedAt = new Date().toISOString();
  return { report, exitCode: code };
}

/**
 * Run guard/status/resume/erase without writing stdout or --out.
 * `hooks.coreErase` exists for fault-injection tests.
 */
export async function executeErase(options, hooks = {}) {
  const report = newReport();
  const action = options.guard ? 'guard' : options.status ? 'status' : options.resume ? 'resume'
    : options.initGuard ? 'init-guard' : 'erase';
  if ([options.guard, options.status, options.resume, options.initGuard].filter(Boolean).length > 1) {
    throw new Error('--guard、--status、--resume、--init-guard 互斥');
  }
  if (options.reload && action !== 'erase') throw new Error('--reload 只能与 erase 同用');
  let stateFile = options.stateFile ? path.resolve(options.stateFile)
    : options.workspace ? defaultStateFile(options.workspace) : null;
  if (!stateFile) throw new Error('需要 --workspace 或 --state-file');
  report.stateFile = stateFile;
  let state = null;
  try {
    state = readState(stateFile);
  } catch (error) {
    // Both guard and status fail closed on unreadable/corrupt durable state.
    report.error = error.message;
    report.guard = { allowTraffic: false, reason: 'state_unreadable' };
    return { report, exitCode: 2 };
  }

  if (action === 'init-guard') {
    if (state !== null) {
      report.state = stateSummary(stateFile, state);
      const pending = isPending(state);
      const guard = { allowTraffic: !pending, reason: pending ? 'pending_engine_erase' : 'no_pending_intent' };
      report.guard = guard;
      if (pending) report.error = `已有未完成擦除 ${state.attemptId}（阶段 ${state.phase}）；拒绝用初始化覆盖 pending 状态`;
      const summary = {
        schema: 'agfm-host-engine-erase-check-v1', action, ...report.state,
        alreadyInitialized: true, guard, ...(pending ? { error: report.error } : {}),
      };
      return { report: summary, exitCode: pending ? 2 : 0 };
    }
    try {
      const workspace = options.workspace ? path.resolve(options.workspace) : '';
      const initialized = idleState(workspace);
      persistState(stateFile, initialized);
      report.state = stateSummary(stateFile, initialized);
      const summary = {
        schema: 'agfm-host-engine-erase-check-v1', action, ...report.state,
        alreadyInitialized: false,
        guard: { allowTraffic: true, reason: 'no_pending_intent' },
      };
      return { report: summary, exitCode: 0 };
    } catch (error) {
      report.error = error instanceof Error ? error.message : String(error);
      report.guard = { allowTraffic: false, reason: 'state_persist_failed' };
      return { report, exitCode: 2 };
    }
  }

  if (action === 'guard' || action === 'status') {
    report.state = stateSummary(stateFile, state);
    if (state === null) {
      report.guard = { allowTraffic: false, reason: 'guard_uninitialized' };
    } else if (isPending(state)) {
      report.guard = { allowTraffic: false, reason: 'pending_engine_erase' };
    } else {
      report.guard = { allowTraffic: true, reason: 'no_pending_intent' };
    }
    const summary = { schema: 'agfm-host-engine-erase-check-v1', action, ...report.state, guard: report.guard };
    const blocked = state === null || isPending(state);
    return { report: summary, exitCode: action === 'guard' && blocked ? 2 : 0 };
  }

  if (action === 'erase') {
    if (isPending(state)) {
      report.state = stateSummary(stateFile, state);
      report.error = `已有未完成擦除 ${state.attemptId}（阶段 ${state.phase}）；先 --resume，期间 guard 必须阻止推理流量`;
      return { report, exitCode: 2 };
    }
    if (!options.workspace || !options.docId) throw new Error('erase 需要 --workspace 与 --doc-id');
    if (!options.iOwnEngine) throw new Error('拒绝执行：调用方必须暂停引擎流量并用 --i-own-engine 确认独占所有权');
    const config = {
      workspace: path.resolve(options.workspace),
      docId: options.docId,
      base: (options['basalt-base'] ?? 'http://127.0.0.1:8080').replace(/\/+$/, ''),
      agfm: path.resolve(options.agfm ?? (process.platform === 'win32' ? 'target/debug/agfm.exe' : 'target/debug/agfm')),
      timeoutMs: Number(options['timeout-ms'] ?? 120000),
    };
    if (!Number.isFinite(config.timeoutMs) || config.timeoutMs <= 0) throw new Error('--timeout-ms 必须为正数');
    stateFile = options.stateFile ? path.resolve(options.stateFile) : defaultStateFile(config.workspace);
    report.stateFile = stateFile;
    const before = await http(config, '/v1/status');
    if (before.status !== 200 || !before.json) throw new Error(`无法读取 Basalt 状态: HTTP ${before.status}`);
    const loaded = loadedModels(before);
    if (loaded.length !== 1) {
      throw new Error(`此宿主适配器只接管恰好一个 loaded 模型；当前 ${loaded.length} 个。未写入意图、未擦除。`);
    }
    const model = options.model ?? loaded[0].id;
    if (loaded[0].id !== model) throw new Error(`指定模型 ${model} 不是唯一 loaded 模型 ${loaded[0].id}`);
    if (before.json.models.some(entry => !['loaded', 'unloaded'].includes(entry.status?.value))) {
      throw new Error('存在 loading/transition 中或未知状态的模型；未写入意图、未擦除');
    }
    const now = new Date().toISOString();
    state = {
      schema: STATE_SCHEMA,
      attemptId: crypto.randomUUID(),
      createdAt: now,
      updatedAt: now,
      workspace: config.workspace,
      docId: config.docId,
      base: config.base,
      model,
      agfm: config.agfm,
      timeoutMs: config.timeoutMs,
      reloadRequested: options.reload === true,
      phase: 'prepared',
      completedSteps: [],
      modelMetadataBefore: modelMetadata(before, model),
      core: null,
    };
    // The intent must be durable before the first destructive action, and its
    // default location is beside—not inside—the workspace Core may scrub.
    persistState(stateFile, state);
    report.resumed = false;
  } else {
    if (!isPending(state)) throw new Error(`没有待恢复的宿主擦除意图: ${stateFile}`);
    report.resumed = true;
  }

  report.attemptId = state.attemptId;
  report.phase = state.phase;
  report.state = stateSummary(stateFile, state);
  try {
    await driveIntent(state, stateFile, report, { coreErase: hooks.coreErase ?? realCoreErase });
    // Keep a sanitized completed marker. A missing file is now proof that
    // initialization was lost, while pending losses still fail closed.
    const completed = idleState(state.workspace);
    persistState(stateFile, completed);
    report.stateCleared = true;
    report.state = stateSummary(stateFile, completed);
    const exitCode = report.verifiedHostClean ? 0 : 3;
    return finish(report, exitCode);
  } catch (error) {
    report.error = error instanceof Error ? error.message : String(error);
    report.phase = state.phase;
    report.state = stateSummary(stateFile, state);
    try { persistState(stateFile, state); } catch (persistError) {
      report.statePersistError = persistError.message;
      report.guard = { allowTraffic: false, reason: 'state_persist_failed' };
    }
    return finish(report, 2);
  }
}

function help() {
  console.log([
    '用法:',
    '  node scripts/erase-with-basalt.mjs --workspace DIR --doc-id ID --i-own-engine [--reload] [选项]',
    '  node scripts/erase-with-basalt.mjs --init-guard [--workspace DIR | --state-file FILE]',
    '  node scripts/erase-with-basalt.mjs --resume [--workspace DIR | --state-file FILE] [--out FILE]',
    '  node scripts/erase-with-basalt.mjs --guard [--workspace DIR | --state-file FILE]',
    '  node scripts/erase-with-basalt.mjs --status [--workspace DIR | --state-file FILE]',
    '',
    '首次部署或状态丢失后，先确认引擎干净，再显式执行 --init-guard 初始化持久标记。',
    '流量闸必须在每个推理请求前调用 --guard：退出 0 才放行；退出 2 表示未初始化、擦除未完成或状态不可读，必须拒绝流量。',
    'erase 在破坏性动作前原子写意图到 workspace 外的状态文件（默认 <workspace>.agfm-host-erase.json），成功后只保留不含目标的 completed 标记。',
    '--resume 从最后已确认阶段幂等继续；Core 与 Basalt 操作都不是跨资源事务。',
    '',
    '选项:',
    '  --basalt-base URL   默认 http://127.0.0.1:8080',
    '  --model NAME        默认使用状态中唯一 loaded 模型',
    '  --agfm PATH         默认 target/debug/agfm(.exe)',
    '  --state-file FILE   持久状态文件；自定义时 init-guard、guard 与 resume 必须使用同一文件',
    '  --reload            unload 确认后重新加载并核对 loaded=true',
    '  --out FILE          同时写 JSON 报告',
    '  --timeout-ms N      单次 HTTP 超时，默认 120000',
  ].join('\n'));
}

async function cliMain(argv) {
  let options;
  try {
    options = parseCli(argv);
  } catch (error) {
    process.stderr.write(`${error.message}\n`);
    return 2;
  }
  if (options.help) { help(); return 0; }
  try {
    const result = await executeErase(options);
    const output = `${JSON.stringify(result.report, null, 2)}\n`;
    if (options.out) {
      fs.mkdirSync(path.dirname(path.resolve(options.out)), { recursive: true });
      fs.writeFileSync(path.resolve(options.out), output);
    }
    process.stdout.write(output);
    return result.exitCode;
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    return 2;
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = await cliMain(process.argv.slice(2));
}
