#!/usr/bin/env node
// Safe power-loss approximation: repeatedly TerminateProcess/SIGKILL a persistent batch writer,
// then inspect on-disk state, run doctor, recover, and verify atomic whole-batch outcomes.
// This does NOT cut power or flush/evict the OS page cache, and therefore cannot prove power-loss durability.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { performance } from 'node:perf_hooks';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const exe = process.platform === 'win32' ? '.exe' : '';
const agfm = path.join(root, 'target', 'debug', `agfm${exe}`);
const writer = path.join(root, 'target', 'debug', 'examples', `crash_writer${exe}`);
const batchSize = 32;
const payloadBytes = 512;
const delaysMs = [0, 1, 2, 5, 10, 20, 40, 70, 110, 150, 220, 300, 340, 380, 420, 460, 500, 600, 700, 800, 900, 1000, 1200, 1500];

function parseOut(argv) {
  let out = null;
  let keep = false;
  for (let index = 0; index < argv.length; index++) {
    if (argv[index] === '--out') out = path.resolve(argv[++index]);
    else if (argv[index].startsWith('--out=')) out = path.resolve(argv[index].slice(6));
    else if (argv[index] === '--keep-workspace') keep = true;
    else if (argv[index] === '--help' || argv[index] === '-h') {
      console.log('用法: node scripts/process-kill-recovery.mjs [--out FILE] [--keep-workspace]');
      process.exit(0);
    } else throw new Error(`未知参数: ${argv[index]}`);
  }
  return { out, keep };
}

function filesBelow(directory) {
  if (!fs.existsSync(directory)) return [];
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap(entry => {
    const target = path.join(directory, entry.name);
    return entry.isDirectory() ? filesBelow(target) : [target];
  });
}

function relativeFilesBelow(workspace, directory, predicate = () => true) {
  return filesBelow(directory)
    .filter(predicate)
    .map(file => path.relative(workspace, file).replaceAll('\\', '/'))
    .sort();
}

function runCli(workspace, args, accepted = [0]) {
  const result = spawnSync(agfm, ['-w', workspace, '--json', ...args], { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
  if (result.error) throw result.error;
  let json;
  try {
    json = JSON.parse(result.stdout);
  } catch {
    throw new Error(`agfm 未返回 JSON（exit=${result.status}）: ${args.join(' ')}\n${result.stdout.slice(0, 1200)}\n${result.stderr}`);
  }
  if (!accepted.includes(result.status)) {
    throw new Error(`agfm exit=${result.status}: ${args.join(' ')}\n${result.stdout.slice(0, 1200)}\n${result.stderr}`);
  }
  return { status: result.status, json };
}

async function runTrial(workspace, delayMs, trialIndex) {
  fs.mkdirSync(workspace);
  const child = spawn(writer, [workspace, String(batchSize), '100000', String(payloadBytes)], { stdio: ['ignore', 'pipe', 'pipe'] });
  let stdout = '';
  let stderr = '';
  const starts = [];
  const dones = [];
  let scheduled = false;
  let killSent = false;
  let timer = null;
  let resolveExit;
  const exited = new Promise(resolve => { resolveExit = resolve; });
  let finished = false;
  const finish = result => {
    if (!finished) {
      finished = true;
      resolveExit(result);
    }
  };
  child.stdout.on('data', chunk => {
    stdout += chunk.toString('utf8');
    const parts = stdout.split(/\r?\n/);
    stdout = parts.pop();
    for (const line of parts) {
      const start = /^START (\d+)$/.exec(line);
      if (start) {
        starts.push(Number(start[1]));
        if (!scheduled) {
          scheduled = true;
          timer = setTimeout(() => {
            killSent = child.kill('SIGKILL');
          }, delayMs);
        }
      }
      const done = /^DONE (\d+) (\d+)$/.exec(line);
      if (done) dones.push({ batch: Number(done[1]), micros: Number(done[2]) });
    }
  });
  child.stderr.on('data', chunk => { stderr += chunk.toString('utf8'); });
  child.on('error', error => finish({ error }));
  // 'close' fires after stdout/stderr have drained, so completed batch messages are not missed.
  child.on('close', (code, signal) => finish({ code, signal }));
  const safety = setTimeout(() => { child.kill('SIGKILL'); }, 20_000);
  const exit = await exited;
  clearTimeout(safety);
  if (timer) clearTimeout(timer);
  if (exit.error) throw exit.error;
  if (!scheduled) throw new Error(`writer 没有开始批次: code=${exit.code} signal=${exit.signal} stderr=${stderr}`);
  // Parse a final complete line if the last chunk ended with a newline.
  if (/^DONE (\d+) (\d+)$/.test(stdout)) {
    const done = /^DONE (\d+) (\d+)$/.exec(stdout);
    dones.push({ batch: Number(done[1]), micros: Number(done[2]) });
  }

  // Observe the state on disk before any recovery-capable command opens the workspace.
  const txRoot = path.join(workspace, '.agfm-batch-tx');
  const transactionDirectories = fs.existsSync(txRoot)
    ? fs.readdirSync(txRoot, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name).sort()
    : [];
  const manifests = transactionDirectories.map(directory => {
    const file = path.join(txRoot, directory, 'manifest.json');
    let state = null;
    if (fs.existsSync(file)) {
      try {
        state = JSON.parse(fs.readFileSync(file, 'utf8')).state ?? null;
      } catch {
        state = 'unparseable';
      }
    } else {
      state = 'missing_or_unparseable';
    }
    return { directory, state };
  });
  const preRecovery = {
    transactionDirectories,
    manifestStates: manifests.map(manifest => manifest.state),
    temporaryFiles: relativeFilesBelow(workspace, workspace, file => path.basename(file).startsWith('.agfm-tmp-')),
    knowledgeJsonFiles: relativeFilesBelow(workspace, path.join(workspace, 'knowledge'), file => file.endsWith('.json')).length,
    backupFiles: filesBelow(txRoot).length,
  };
  const doctorBefore = runCli(workspace, ['doctor'], [0, 2]);
  const recovered = runCli(workspace, ['recover'], [0]);
  const doctorAfter = runCli(workspace, ['doctor'], [0, 2]);
  const stats = runCli(workspace, ['stats']).json;
  const docs = runCli(workspace, ['knowledge', 'list']).json;
  const txStillExists = fs.existsSync(txRoot);
  const temporaryFilesAfter = relativeFilesBelow(workspace, workspace, file => path.basename(file).startsWith('.agfm-tmp-'));
  const count = docs.length;
  const batches = count / batchSize;
  const integerBatches = Number.isInteger(batches);
  const completedBatches = dones.map(done => done.batch);
  const expectedIds = new Set();
  const structuralErrors = [];
  for (let batch = 0; batch < (integerBatches ? batches : 0); batch++) {
    for (let item = 0; item < batchSize; item++) {
      const id = `crash-${String(batch).padStart(4, '0')}-${String(item).padStart(3, '0')}`;
      expectedIds.add(id);
      const doc = docs.find(candidate => candidate.doc_id === id);
      if (!doc) {
        structuralErrors.push(`missing ${id}`);
        continue;
      }
      const prefix = `BATCH-${String(batch).padStart(4, '0')}-DOC-${String(item).padStart(3, '0')} | `;
      const payload = doc.text?.slice(prefix.length) ?? '';
      if (!doc.text?.startsWith(prefix) || payload.length !== payloadBytes || !/^[a-z0-9]+$/.test(payload)
        || doc.category !== `crash-workload-${String(batch).padStart(4, '0')}-${String(item).padStart(3, '0')}`
        || doc.verified !== true || doc.provenance !== 'user' || doc.source !== 'crash-writer') {
        structuralErrors.push(`invalid content or metadata ${id}`);
      }
    }
  }
  const unexpectedIds = docs.map(doc => doc.doc_id).filter(id => !expectedIds.has(id));
  const checks = {
    supervisorKilled: killSent && exit.code === null && exit.signal === 'SIGKILL',
    doctorPreRecoveryMatchesDiskState: transactionDirectories.length > 0
      ? doctorBefore.status === 2 && doctorBefore.json.healthy === false
        && doctorBefore.json.issues.some(issue => issue.layer === 'transactions')
      : doctorBefore.status === 0 && doctorBefore.json.healthy === true && doctorBefore.json.issues.length === 0,
    finalCountWholeBatches: integerBatches && count === batches * batchSize,
    finalCountCompatibleWithReportedDones: integerBatches && (batches === completedBatches.length || batches === completedBatches.length + 1),
    noPartialOrForeignDocuments: structuralErrors.length === 0 && unexpectedIds.length === 0,
    statsCountMatchesList: stats.knowledge_docs === count,
    doctorHealthyAfterRecover: doctorAfter.status === 0 && doctorAfter.json.healthy === true && doctorAfter.json.issues.length === 0,
    transactionDirectoryRemoved: !txStillExists,
    backupTreeRemoved: filesBelow(txRoot).length === 0,
  };
  return {
    trial: trialIndex,
    delayAfterStartMs: delayMs,
    elapsed: null,
    exitCode: exit.code,
    exitSignal: exit.signal,
    supervisorKillReturned: killSent,
    startMessages: starts.length,
    completedBatches,
    completedBatchDurationsMs: dones.map(done => Number((done.micros / 1000).toFixed(2))),
    stderrLength: stderr.length,
    preRecovery,
    doctorBefore: {
      exitCode: doctorBefore.status, healthy: doctorBefore.json.healthy,
      issues: doctorBefore.json.issues.map(issue => ({ layer: issue.layer, message: issue.message })),
    },
    recoveredTransactions: recovered.json.recovered_transactions,
    doctorAfter: {
      exitCode: doctorAfter.status, healthy: doctorAfter.json.healthy, issues: doctorAfter.json.issues.length,
    },
    finalKnowledgeDocs: count,
    finalWholeBatches: integerBatches ? batches : null,
    temporaryFilesAfterRecover: temporaryFilesAfter,
    structuralErrors: structuralErrors.slice(0, 8),
    unexpectedIds: unexpectedIds.slice(0, 8),
    checks,
  };
}

async function main() {
  const options = parseOut(process.argv.slice(2));
  if (!fs.existsSync(agfm) || !fs.existsSync(writer)) {
    throw new Error('先运行 cargo build --locked --bin agfm --example crash_writer');
  }
  const workspaceRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'agfm-powerloss-'));
  const trials = [];
  try {
    for (let index = 0; index < delaysMs.length; index++) {
      const started = performance.now();
      const result = await runTrial(path.join(workspaceRoot, `trial-${String(index).padStart(2, '0')}`), delaysMs[index], index);
      result.elapsedMs = Math.round(performance.now() - started);
      trials.push(result);
      console.log(`trial ${index} delay=${delaysMs[index]}ms doneBeforeKill=${result.completedBatches.length} tx=${result.preRecovery.manifestStates.join('|') || '-'} liveDocs=${result.preRecovery.knowledgeJsonFiles} -> docs=${result.finalKnowledgeDocs} tmpBefore=${result.preRecovery.temporaryFiles.length} tmpAfter=${result.temporaryFilesAfterRecover.length}`);
    }
    const allChecks = [
      'supervisorKilled', 'doctorPreRecoveryMatchesDiskState', 'finalCountWholeBatches', 'finalCountCompatibleWithReportedDones',
      'noPartialOrForeignDocuments', 'statsCountMatchesList', 'doctorHealthyAfterRecover',
      'transactionDirectoryRemoved', 'backupTreeRemoved',
    ];
    const summary = {
      trials: trials.length,
      checksPerTrial: allChecks.length,
      passedCheckInstances: trials.reduce((sum, trial) => sum + allChecks.filter(name => trial.checks[name]).length, 0),
      totalCheckInstances: trials.length * allChecks.length,
      killedWhileTransactionPresent: trials.filter(trial => trial.preRecovery.transactionDirectories.length > 0).length,
      manifestStatesObserved: [...new Set(trials.flatMap(trial => trial.preRecovery.manifestStates))],
      trialsWithPartiallyWrittenLiveDocs: trials.filter(trial => trial.preRecovery.knowledgeJsonFiles % batchSize !== 0).length,
      recoveredTransactionCount: trials.reduce((sum, trial) => sum + trial.recoveredTransactions.length, 0),
      trialsLeavingAtomicTempFiles: trials.filter(trial => trial.temporaryFilesAfterRecover.length > 0).length,
      tempFilesRemaining: trials.reduce((sum, trial) => sum + trial.temporaryFilesAfterRecover.length, 0),
      failed: trials.flatMap(trial => allChecks.filter(name => !trial.checks[name]).map(name => `trial-${trial.trial}:${name}`)),
    };
    const report = {
      schema: 'agfm-process-kill-recovery-v1',
      when: new Date().toISOString(),
      scope: 'forced process termination (SIGKILL/TerminateProcess), not power cut; OS page cache and disk controller cache remain intact',
      workload: { executable: 'target/debug/examples/crash_writer', batchSize, payloadBytes, delayScheduleMs: delaysMs },
      summary,
      checks: allChecks,
      trials,
    };
    if (options.out) {
      fs.mkdirSync(path.dirname(options.out), { recursive: true });
      fs.writeFileSync(options.out, JSON.stringify(report, null, 2) + '\n', 'utf8');
      console.log(`REPORT ${options.out}`);
    }
    console.log('SUMMARY');
    console.log(JSON.stringify(summary, null, 2));
    if (summary.failed.length > 0) throw new Error(`强杀恢复有未通过项: ${summary.failed.join(', ')}`);
  } finally {
    if (options.keep) console.log(`WORKSPACE ${workspaceRoot}`);
    else fs.rmSync(workspaceRoot, { recursive: true, force: true });
  }
}

main().catch(error => {
  console.error(error?.stack ?? String(error));
  process.exitCode = 1;
});
