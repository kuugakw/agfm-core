#!/usr/bin/env node
// Real CLI/disk smoke checks for host-only governance and operations not requiring a model:
// decision gates, behavior tri-state, workspace admission, diagnostics, stats and usage.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function parseOut(argv) {
  let out = null;
  for (const raw of argv) {
    if (raw === '--out') out = path.resolve(argv[argv.indexOf(raw) + 1]);
    else if (raw.startsWith('--out=')) out = path.resolve(raw.slice(6));
  }
  return out;
}

function filesBelow(directory) {
  if (!fs.existsSync(directory)) return [];
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap(entry => {
    const target = path.join(directory, entry.name);
    return entry.isDirectory() ? filesBelow(target) : [target];
  });
}

function main() {
  const out = parseOut(process.argv.slice(2));
  const agfm = path.join(root, 'target', 'debug', process.platform === 'win32' ? 'agfm.exe' : 'agfm');
  if (!fs.existsSync(agfm)) throw new Error('先运行 cargo build --locked --bin agfm');
  const workspaceRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'agfm-host-'));
  let cliCalls = 0;
  try {
    const cli = (workspace, args, settings = {}) => {
      cliCalls++;
      const accepted = settings.accepted ?? [0];
      const result = spawnSync(agfm, ['-w', workspace, '--json', ...args], {
        encoding: 'utf8',
        maxBuffer: 8 * 1024 * 1024,
        env: { ...process.env, ...(settings.env ?? {}) },
      });
      if (result.error) throw result.error;
      let json = null;
      try {
        json = JSON.parse(result.stdout);
      } catch {
        // Report unexpected non-JSON output below.
      }
      if (!accepted.includes(result.status) || json === null) {
        throw new Error(`agfm 退出码 ${result.status}: ${args.join(' ')}\n${result.stdout}\n${result.stderr}`);
      }
      return { status: result.status, json };
    };
    const checks = {};
    const report = {};

    // Decision review gates and persistence.
    const decisionWs = path.join(workspaceRoot, 'decisions');
    fs.mkdirSync(decisionWs);
    const low = cli(decisionWs, ['decide', '整理项目文件', '--risk', 'low']).json;
    const missing = cli(decisionWs, ['decide', '重装依赖', '--risk', 'high'], { accepted: [0, 3] }).json;
    const noRecovery = cli(decisionWs, [
      'decide', '重装依赖', '--risk', 'high', '--thesis', '修复损坏库', '--antithesis', '可能中断服务', '--irreversible', 'false',
    ], { accepted: [0, 3, 4] }).json;
    const recoverable = cli(decisionWs, [
      'decide', '重装依赖', '--risk', 'high', '--thesis', '修复损坏库', '--antithesis', '可能中断服务',
      '--irreversible', 'false', '--recoverable-via', '回滚到上一个 lockfile 快照',
    ]).json;
    const irreversible = cli(decisionWs, [
      'decide', '删除唯一备份', '--risk', 'high', '--thesis', '释放空间', '--antithesis', '无法恢复',
      '--irreversible', 'true', '--recoverable-via', '无',
    ], { accepted: [0, 3, 4] }).json;
    const reviewFiles = filesBelow(path.join(decisionWs, 'workflow', 'reviews'));
    report.decisions = { low, missing, noRecovery, recoverable, irreversible, persistedReviewFiles: reviewFiles.length };
    Object.assign(checks, {
      decisions_low_risk_auto_approved: low.outcome === 'approved' && low.approved === true && low.reviewed === false && low.audit.gate === 'auto',
      decisions_high_risk_missing_sides_blocks: missing.outcome === 'needs_more_info' && missing.approved === false && missing.audit.gate === 'missing_sides',
      decisions_reversible_without_recovery_blocks: noRecovery.outcome === 'needs_more_info' && noRecovery.approved === false && noRecovery.audit.gate === 'missing_recovery',
      decisions_recoverable_high_risk_approved: recoverable.outcome === 'approved' && recoverable.approved === true
        && recoverable.audit.gate === 'recoverable' && recoverable.reason.includes('lockfile'),
      decisions_irreversible_rejected_even_with_recovery_text: irreversible.outcome === 'rejected' && irreversible.approved === false
        && irreversible.audit.gate === 'irreversible',
      decisions_persisted_audit_records: reviewFiles.length === 5 && reviewFiles.every(file => JSON.parse(fs.readFileSync(file, 'utf8')).decision_id),
    });

    // Behavior tri-state lifecycle with persisted transition audit.
    const behaviorWs = path.join(workspaceRoot, 'behaviors');
    fs.mkdirSync(behaviorWs);
    const registered = cli(behaviorWs, [
      'behavior', 'register', 'handle_timeout', '--pattern', '重试3次然后记录错误并通知用户', '--description', '超时处理',
    ]).json;
    const done = cli(behaviorWs, ['behavior', 'complete', 'handle_timeout']).json;
    const activated = cli(behaviorWs, ['behavior', 'activate', 'handle_timeout']).json;
    const retired = cli(behaviorWs, ['behavior', 'retire', 'handle_timeout']).json;
    const finalBehavior = cli(behaviorWs, ['behavior', 'get', 'handle_timeout']).json;
    const transitionLines = fs.readFileSync(path.join(behaviorWs, 'workflow', 'transitions.log'), 'utf8').trim().split(/\r?\n/).map(line => JSON.parse(line));
    report.behaviors = {
      registered: { behaviorId: registered.behavior_id, status: registered.status, pattern: registered.pattern },
      transitions: [done.status, activated.status, retired.status],
      final: { status: finalBehavior.status, pattern: finalBehavior.pattern, description: finalBehavior.description },
      transitionLog: transitionLines.map(entry => ({ from: entry.from, to: entry.to })),
    };
    Object.assign(checks, {
      behaviors_register_starts_in_progress: registered.behavior_id === 'handle_timeout' && registered.status === 'in_progress'
        && registered.pattern === '重试3次然后记录错误并通知用户',
      behaviors_transitions_are_done_in_progress_retired: done.status === 'done' && activated.status === 'in_progress' && retired.status === 'retired',
      behaviors_final_readback_keeps_definition: finalBehavior.status === 'retired'
        && finalBehavior.pattern === '重试3次然后记录错误并通知用户' && finalBehavior.description === '超时处理',
      behaviors_transition_log_audits_all_three_changes: transitionLines.length === 3
        && transitionLines[0].from === 'in_progress' && transitionLines[0].to === 'done'
        && transitionLines[1].to === 'in_progress' && transitionLines[2].to === 'retired',
    });

    // Workspace admission: writes can be blocked without making existing data unreadable; removing the gate allows writing.
    const opsWs = path.join(workspaceRoot, 'ops');
    fs.mkdirSync(opsWs);
    const blocked = cli(opsWs, ['remember', '低门槛写入测试', '--doc-id', 'admission-doc'], { env: { AGFM_WORKSPACE_ADMISSION_BYTES: '1' }, accepted: [1] });
    const allowed = cli(opsWs, ['remember', '正常写入测试', '--doc-id', 'ok-doc']).json;
    cli(opsWs, ['stage', 'state', '健康流水行', '--source', 'smoke']);
    const healthy = cli(opsWs, ['doctor']).json;
    const stats = cli(opsWs, ['stats']).json;
    const usage = cli(opsWs, ['usage']).json;
    const recovered = cli(opsWs, ['recover']);
    report.operations = {
      admissionBlocked: { exitCode: blocked.status, ok: blocked.json.ok, error: blocked.json.error },
      normalWrite: { docId: allowed.doc?.doc_id, status: allowed.status },
      healthy: { healthy: healthy.healthy, busy: healthy.busy, checkedFiles: healthy.checked_files, issues: healthy.issues.length, totalBytes: healthy.workspace_usage.total_bytes },
      stats: {
        knowledgeDocs: stats.knowledge_docs, stagingRecords: stats.staging_records, snapshots: stats.snapshots, checkpoints: stats.memory_checkpoints,
      },
      usage: { totalBytes: usage.total_bytes, byArea: usage.by_area },
      recoverHealthyExit: recovered.status,
      recoveredTransactions: recovered.json.recovered_transactions,
      recoveredHealthy: recovered.json.report?.healthy,
    };
    Object.assign(checks, {
      admission_blocks_write_above_limit: blocked.status === 1 && blocked.json.ok === false && /写入门槛/.test(blocked.json.error),
      admission_without_gate_allows_write: allowed.status.created === 'created' || allowed.status === 'created' || allowed.doc?.doc_id === 'ok-doc',
      doctor_reports_healthy_workspace: healthy.healthy === true && healthy.busy === false && healthy.issues.length === 0 && healthy.checked_files >= 4,
      stats_reflect_persisted_knowledge_and_staging: stats.knowledge_docs === 1 && stats.staging_records === 1 && stats.snapshots === 0 && stats.memory_checkpoints === 0,
      usage_matches_doctor_accounting: usage.total_bytes === healthy.workspace_usage.total_bytes && usage.total_bytes > 0
        && JSON.stringify(usage.by_area) === JSON.stringify(healthy.workspace_usage.by_area),
      recover_healthy_workspace_succeeds: recovered.status === 0 && recovered.json.report?.healthy === true
        && recovered.json.recovered_transactions.length === 0,
    });

    // Deliberate isolated corrupt JSONL line: diagnostics must detect it with exit 2 and a relative location.
    const stagingFiles = filesBelow(path.join(opsWs, 'staging')).filter(file => file.endsWith('.jsonl'));
    if (stagingFiles.length !== 1) throw new Error(`期望一个 staging 文件，实际 ${stagingFiles.length}`);
    fs.appendFileSync(stagingFiles[0], '{broken-json\n', 'utf8');
    const corrupt = cli(opsWs, ['doctor'], { accepted: [2] }).json;
    report.operations.corruptDoctor = {
      exitCode: 2,
      healthy: corrupt.healthy,
      issues: corrupt.issues.map(issue => ({ layer: issue.layer, path: issue.path, line: issue.line, message: issue.message })),
    };
    checks.doctor_detects_corrupt_jsonl_with_exit_two = corrupt.healthy === false
      && corrupt.issues.some(issue => issue.layer === 'staging' && issue.line === 2 && issue.path.startsWith('staging'));

    const failed = Object.entries(checks).filter(([, pass]) => !pass).map(([name]) => name);
    const output = {
      schema: 'agfm-host-capabilities-smoke-v1',
      when: new Date().toISOString(),
      options: { agfm: path.basename(agfm), out: out ? path.relative(root, out).replaceAll('\\', '/') : null },
      summary: { checks: Object.keys(checks).length, passed: Object.values(checks).filter(Boolean).length, failed, cliCalls },
      checks,
      scenarios: report,
    };
    if (out) {
      fs.mkdirSync(path.dirname(out), { recursive: true });
      fs.writeFileSync(out, JSON.stringify(output, null, 2) + '\n', 'utf8');
      console.log(`REPORT ${out}`);
    }
    console.log(JSON.stringify(output.summary, null, 2));
    console.log(JSON.stringify(checks, null, 2));
    if (failed.length > 0) throw new Error(`宿主能力冒烟有未通过项: ${failed.join(', ')}`);
  } finally {
    fs.rmSync(workspaceRoot, { recursive: true, force: true });
  }
}

try {
  main();
} catch (error) {
  console.error(error?.stack ?? String(error));
  process.exitCode = 1;
}
