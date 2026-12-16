<template>
  <section v-if="data && data.enabled" v-reveal class="agent-panel behavior-panel">
    <header>
      <span class="panel-title">
        <h3>{{ t('stats.agent.fsm.title') }}</h3>
        <Hint :text="t('stats.agent.fsm.subtitle')" :label="t('stats.agent.fsm.title')" />
        <small v-if="data.state === 'ready'">{{ readySubtitle }}</small>
      </span>
      <div class="behavior-actions">
        <button type="button" :disabled="loading" @click="load">
          {{ t('stats.agent.fsm.refresh') }}
        </button>
        <button
          type="button"
          :disabled="!canRebuild || data.state === 'building' || rebuilding"
          :title="canRebuild ? '' : t('stats.agent.fsm.rebuildUnavailable')"
          @click="rebuild"
        >
          {{ data.state === 'building' ? t('stats.agent.fsm.rebuilding') : t('stats.agent.fsm.rebuild') }}
        </button>
      </div>
    </header>

    <p v-if="error" class="agent-error">{{ error }}</p>

    <div v-if="data.state === 'missing'" class="behavior-placeholder">
      {{ t('stats.agent.fsm.missing') }}
    </div>
    <div v-else-if="data.state === 'building'" class="behavior-placeholder">
      {{ t('stats.agent.fsm.building', progressParams) }}
      <progress
        v-if="data.progress && data.progress.traces_total"
        :value="data.progress.traces_done"
        :max="data.progress.traces_total"
      />
    </div>
    <div v-else-if="data.state === 'error'" class="behavior-placeholder">
      {{ data.error || t('stats.agent.fsm.error') }}
    </div>

    <template v-else-if="data.state === 'ready'">
      <div class="behavior-signal-grid">
        <article v-for="tile in signalTiles" :key="tile.key" class="behavior-tile">
          <div class="behavior-tile-label">
            <span>{{ tile.label }}</span>
            <Hint :text="tile.hint" :label="tile.label" />
          </div>
          <div class="behavior-tile-values">
            <div v-for="item in tile.values" :key="item.label" class="behavior-tile-value">
              <small>{{ item.label }}</small>
              <strong>{{ item.value }}</strong>
            </div>
          </div>
        </article>
      </div>

      <div class="chart-card behavior-graph-card">
        <div class="chart-card-heading">
          <h4>{{ t('stats.agent.fsm.graph') }}</h4>
          <label class="behavior-toggle">
            <input v-model="showProbabilities" type="checkbox" />
            {{ t('stats.agent.fsm.probabilities') }}
          </label>
        </div>
        <div class="behavior-graph-meta">
          <span>
            {{ t('stats.agent.fsm.granularity') }}: {{ model.granularity ?? '—' }}
            <Hint
              :text="t('stats.agent.fsm.metricHelp.granularity')"
              :label="t('stats.agent.fsm.granularity')"
            />
          </span>
          <span>
            {{ t('stats.agent.fsm.states') }}: {{ number(model.state_count) }}
            <Hint
              :text="t('stats.agent.fsm.metricHelp.states')"
              :label="t('stats.agent.fsm.states')"
            />
          </span>
          <span>
            {{ t('stats.agent.fsm.transitions') }}: {{ number(model.transition_count) }}
            <Hint
              :text="t('stats.agent.fsm.metricHelp.transitions')"
              :label="t('stats.agent.fsm.transitions')"
            />
          </span>
          <span>
            {{ t('stats.agent.fsm.fitness') }}: {{ decimal(metrics.corpus_fitness) }}
            <Hint
              :text="t('stats.agent.fsm.metricHelp.fitness')"
              :label="t('stats.agent.fsm.fitness')"
            />
          </span>
        </div>
        <div v-if="graph.nodes.length" class="behavior-graph-layout">
          <div class="behavior-canvas">
            <EChart :option="graphOption" :aria-label="t('stats.agent.fsm.graph')" @click="onChartClick" />
          </div>
          <aside class="behavior-detail">
            <div class="behavior-detail-heading">
              <h4>{{ selected ? selected.label : t('stats.agent.fsm.selectedNode') }}</h4>
              <Hint
                v-if="selected"
                :text="nodeHelp(selected)"
                :label="selected.label"
              />
              <span v-if="selected && selected.self_loops" class="behavior-badge">
                {{ t('stats.agent.fsm.selfLoopBadge') }} ↻
              </span>
            </div>
            <template v-if="selected">
              <p>
                {{ t('stats.agent.fsm.visits') }}: {{ number(selected.visits) }}
              </p>
              <h5>{{ t('stats.agent.fsm.outgoing') }}</h5>
              <ul v-if="selectedEdges.length">
                <li v-for="edge in selectedEdges" :key="edge.symbol">
                  <span class="mono">{{ edge.symbol }}</span>
                  <span>{{ number(edge.count) }} · {{ percentage(edge.probability) }}</span>
                </li>
              </ul>
              <p v-else class="behavior-hint">{{ t('stats.agent.fsm.noOutgoing') }}</p>
            </template>
          </aside>
        </div>
        <p v-else class="behavior-hint">{{ t('stats.agent.fsm.emptyGraph') }}</p>
        <p v-if="data.graph && data.graph.truncated" class="behavior-hint">
          {{ t('stats.agent.fsm.truncated') }}
        </p>
      </div>

    </template>
  </section>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';

import { readFsmOverview, rebuildFsm } from '../../../api';
import Hint from '../../../components/Hint.vue';
import { useLocale } from '../../../locale';
import EChart from './EChart.vue';

const { t } = useLocale();
const data = ref(null);
const error = ref('');
const loading = ref(false);
const rebuilding = ref(false);
const selectedId = ref(null);
const showProbabilities = ref(true);
let controller = null;
let pollTimer = null;

const canRebuild = computed(() => Boolean(data.value?.rebuild?.available));
const model = computed(() => data.value?.model ?? {});
const metrics = computed(() => data.value?.metrics ?? {});
const graph = computed(() => data.value?.graph ?? { nodes: [], edges: [] });
const signalTiles = computed(() => [
  {
    key: 'cycle',
    label: t('stats.agent.fsm.cycleRate'),
    values: [
      { label: t('stats.agent.fsm.mean'), value: percentage(metrics.value.mean_cycle_rate, 0) },
      { label: t('stats.agent.fsm.p90'), value: percentage(metrics.value.p90_cycle_rate, 0) },
    ],
    hint: t('stats.agent.fsm.metricHelp.cycleRate'),
  },
  {
    key: 'predictability',
    label: t('stats.agent.fsm.predictability'),
    values: [
      { label: t('stats.agent.fsm.mean'), value: decimal(metrics.value.mean_trace_ce_bits, 1) },
      { label: t('stats.agent.fsm.p90'), value: decimal(metrics.value.p90_trace_ce_bits, 1) },
    ],
    hint: t('stats.agent.fsm.metricHelp.predictability'),
  },
  {
    key: 'peak',
    label: t('stats.agent.fsm.peakSurprise'),
    values: [
      { label: t('stats.agent.fsm.max'), value: decimal(metrics.value.max_surprise_bits, 1) },
    ],
    hint: t('stats.agent.fsm.metricHelp.peakSurprise'),
  },
  {
    key: 'high',
    label: t('stats.agent.fsm.highSurpriseRate'),
    values: [
      { label: t('stats.agent.fsm.share'), value: percentage(metrics.value.high_surprise_rate, 0) },
    ],
    hint: t('stats.agent.fsm.metricHelp.highSurpriseRate'),
  },
  {
    key: 'selfLoop',
    label: t('stats.agent.fsm.selfLoopRate'),
    values: [
      { label: t('stats.agent.fsm.mean'), value: percentage(metrics.value.mean_self_loop_rate, 0) },
    ],
    hint: t('stats.agent.fsm.metricHelp.selfLoopRate'),
  },
]);
const selected = computed(
  () => graph.value.nodes.find((node) => node.id === selectedId.value) ?? null,
);
const selectedEdges = computed(() =>
  graph.value.edges
    .filter((edge) => edge.source === selectedId.value)
    .sort((left, right) => (right.count ?? 0) - (left.count ?? 0)),
);
const progressParams = computed(() => ({
  done: data.value?.progress?.traces_done ?? 0,
  total: data.value?.progress?.traces_total ?? 0,
}));
const readySubtitle = computed(() => {
  const label = data.value?.reused
    ? t('stats.agent.fsm.upToDate')
    : t('stats.agent.fsm.rebuilt');
  const traces = data.value?.source?.trace_count ?? model.value.trace_count;
  return `${label} · ${traces ?? 0} ${t('stats.agent.fsm.traces').toLowerCase()}`;
});
const graphOption = computed(() => buildGraphOption(graph.value, showProbabilities.value));

onMounted(load);
onBeforeUnmount(() => {
  controller?.abort();
  controller = null;
  clearPoll();
});

async function load() {
  controller?.abort();
  clearPoll();
  const active = new AbortController();
  controller = active;
  loading.value = true;
  error.value = '';
  try {
    const result = await readFsmOverview({ signal: active.signal });
    if (controller !== active) return;
    data.value = result;
    if (result.state === 'building') {
      schedulePoll();
    }
    if (
      selectedId.value != null &&
      !(result.graph?.nodes ?? []).some((node) => node.id === selectedId.value)
    ) {
      selectedId.value = null;
    }
  } catch (cause) {
    if (controller === active && cause.name !== 'AbortError') {
      error.value = cause.message;
    }
  } finally {
    if (controller === active) {
      controller = null;
      loading.value = false;
    }
  }
}

async function rebuild() {
  if (!canRebuild.value || rebuilding.value) return;
  rebuilding.value = true;
  error.value = '';
  try {
    await rebuildFsm();
    data.value = {
      ...(data.value ?? { enabled: true }),
      state: 'building',
      progress: null,
    };
    schedulePoll();
  } catch (cause) {
    error.value = cause.message;
  } finally {
    rebuilding.value = false;
  }
}

function schedulePoll() {
  clearPoll();
  pollTimer = setTimeout(load, 2000);
}

function clearPoll() {
  if (pollTimer != null) {
    clearTimeout(pollTimer);
    pollTimer = null;
  }
}

function onChartClick(params) {
  if (params?.dataType !== 'node') return;
  const raw = String(params.data?.id ?? '');
  const id = raw.startsWith('__loop__') ? raw.slice('__loop__'.length) : raw;
  if (id) selectedId.value = id;
}

function buildGraphOption(value, probabilities) {
  const nodes = value.nodes ?? [];
  const edges = value.edges ?? [];
  const positions = layoutAutomaton(nodes, edges);
  const maxVisits = Math.max(1, ...nodes.map((node) => node.visits ?? 0));
  const maxCount = Math.max(1, ...edges.map((edge) => edge.count ?? 0));
  const nodeById = new Map(nodes.map((node) => [node.id, node]));
  const sizeById = new Map();
  const dataNodes = nodes.map((node) => {
    const visits = node.visits ?? 0;
    const size = Math.max(
      18,
      Math.min(64, 16 + (24 * Math.log2(1 + visits)) / Math.log2(1 + maxVisits)),
    );
    sizeById.set(node.id, size);
    const terminal = !node.is_init && (node.out_degree ?? 0) === 0;
    const hasLoop = (node.self_loops ?? 0) > 0;
    const [x, y] = positions.get(node.id) ?? [480, 280];
    return {
      id: node.id,
      name: node.id,
      x,
      y,
      symbolSize: size,
      value: visits,
      itemStyle: {
        color: node.is_init ? '#4c9aff' : terminal ? '#f59e0b' : '#22c55e',
        borderColor: hasLoop ? '#a855f7' : 'transparent',
        borderWidth: hasLoop ? 3 : 1.5,
      },
      label: {
        show: true,
        color: '#111827',
        fontSize: 11,
        formatter: hasLoop ? `${node.label} ↻` : node.label,
      },
    };
  });

  const rings = [];
  for (const node of nodes) {
    if ((node.self_loops ?? 0) <= 0) continue;
    const [x, y] = positions.get(node.id) ?? [480, 280];
    rings.push({
      id: `__loop__${node.id}`,
      name: node.id,
      x,
      y,
      symbol: 'circle',
      symbolSize: (sizeById.get(node.id) ?? 18) + 18,
      value: 0,
      itemStyle: { color: 'transparent', borderColor: 'transparent', borderWidth: 2.5 },
      label: { show: false },
      tooltip: { show: false },
    });
  }

  const links = edges
    .filter((edge) => edge.source !== edge.target)
    .map((edge) => {
      const probability = Number(edge.probability ?? 0);
      return {
        source: edge.source,
        target: edge.target,
        activity: edge.symbol,
        value: edge.count,
        probability,
        lineStyle: {
          width: Math.max(1, 1 + (4 * (edge.count ?? 0)) / maxCount),
          curveness: 0.18,
          opacity: 0.8,
          color: '#94a3b8',
        },
        label: {
          show: probabilities && probability >= 0.1,
          formatter: `${(probability * 100).toFixed(0)}%`,
          fontSize: 9,
          color: '#475569',
          backgroundColor: 'rgba(226, 232, 240, 0.85)',
          padding: [1, 3],
          borderRadius: 2,
        },
      };
    });

  return {
    tooltip: {
      formatter: (params) => {
        if (params.dataType === 'edge') {
          const edge = params.data;
          return `<b>${escapeHtml(edge.activity)}</b><br/>count: ${edge.value}` +
            `<br/>P(target | source): ${(Number(edge.probability ?? 0) * 100).toFixed(1)}%`;
        }
        const raw = String(params.data?.id ?? '');
        const id = raw.startsWith('__loop__') ? raw.slice('__loop__'.length) : raw;
        const node = nodeById.get(id);
        if (!node) return '';
        return `<b>${escapeHtml(node.label)}</b><br/>visits: ${node.visits ?? 0}` +
          `<br/>out-degree: ${node.out_degree ?? 0}<br/>self-loops: ${node.self_loops ?? 0}`;
      },
    },
    series: [
      {
        type: 'graph',
        layout: 'none',
        roam: true,
        draggable: false,
        data: [...rings, ...dataNodes],
        links,
        edgeSymbol: ['none', 'arrow'],
        edgeSymbolSize: 6,
        label: { show: true },
        emphasis: { focus: 'adjacency', lineStyle: { width: 4 } },
      },
    ],
  };
}

const CATEGORY_EXAMPLES = {
  vcs: 'git, gh',
  package: 'pip, npm, cargo',
  build: 'make, gcc, rustc',
  test: 'pytest, jest, tox',
  search: 'grep, rg, find',
  file: 'ls, cat, sed',
  process: 'ps, nproc, free',
  network: 'curl, wget, ssh',
  shell: 'bash, sh, zsh',
  runtime: 'python, node, java',
  container: 'docker, kubectl, podman',
  agent: 'opencode, claude, codex',
};

const COMMAND_CATEGORY = {
  git: 'vcs', hg: 'vcs', svn: 'vcs', jj: 'vcs', gh: 'vcs', glab: 'vcs',
  npm: 'package', npx: 'package', yarn: 'package', pnpm: 'package', pip: 'package',
  pip3: 'package', cargo: 'package', apt: 'package', 'apt-get': 'package',
  dnf: 'package', yum: 'package', apk: 'package', brew: 'package',
  poetry: 'package', uv: 'package', conda: 'package', gem: 'package',
  make: 'build', cmake: 'build', ninja: 'build', gcc: 'build', clang: 'build',
  tsc: 'build', vite: 'build', webpack: 'build', gradle: 'build', mvn: 'build',
  rustc: 'build', esbuild: 'build', rollup: 'build',
  pytest: 'test', jest: 'test', mocha: 'test', ctest: 'test', tox: 'test',
  vitest: 'test', unittest: 'test',
  grep: 'search', rg: 'search', ag: 'search', ack: 'search', find: 'search',
  fd: 'search', locate: 'search', fzf: 'search',
  ls: 'file', cat: 'file', head: 'file', tail: 'file', sed: 'file',
  awk: 'file', cp: 'file', mv: 'file', rm: 'file', mkdir: 'file',
  rmdir: 'file', touch: 'file', chmod: 'file', chown: 'file', stat: 'file',
  tree: 'file', df: 'file', du: 'file', ln: 'file', tee: 'file', less: 'file',
  more: 'file', wc: 'file', sort: 'file', uniq: 'file', cut: 'file',
  tr: 'file', strings: 'file', file: 'file', readlink: 'file',
  realpath: 'file', tar: 'file', zip: 'file', unzip: 'file', gzip: 'file',
  ps: 'process', top: 'process', htop: 'process', kill: 'process',
  pkill: 'process', free: 'process', uptime: 'process', lscpu: 'process',
  nproc: 'process', hostname: 'process', uname: 'process', whoami: 'process',
  id: 'process', env: 'process', printenv: 'process', date: 'process',
  sleep: 'process', systemctl: 'process', service: 'process',
  journalctl: 'process', dmesg: 'process', nice: 'process', taskset: 'process',
  nohup: 'process', timeout: 'process', watch: 'process', xargs: 'process',
  true: 'process', false: 'process',
  curl: 'network', wget: 'network', nc: 'network', netcat: 'network',
  ping: 'network', ssh: 'network', scp: 'network', rsync: 'network',
  dig: 'network', nslookup: 'network', traceroute: 'network', ss: 'network',
  netstat: 'network', openssl: 'network',
  bash: 'shell', sh: 'shell', zsh: 'shell', fish: 'shell', dash: 'shell',
  python: 'runtime', python3: 'runtime', node: 'runtime', nodejs: 'runtime',
  deno: 'runtime', bun: 'runtime', ruby: 'runtime', perl: 'runtime',
  php: 'runtime', java: 'runtime', dotnet: 'runtime', go: 'runtime',
  docker: 'container', podman: 'container', kubectl: 'container',
  helm: 'container', nerdctl: 'container',
  opencode: 'agent', claude: 'agent', codex: 'agent', aider: 'agent',
  cursor: 'agent',
};

const COMMAND_HELP = {
  git: { key: 'git', examples: 'status, diff, commit' },
  gh: { key: 'gh', examples: 'pr list, issue view' },
  python: { key: 'python', examples: '-m pytest, script.py' },
  python3: { key: 'python', examples: '-m pytest, script.py' },
  pip: { key: 'pip', examples: 'install, list, freeze' },
  pip3: { key: 'pip', examples: 'install, list, freeze' },
  npm: { key: 'npm', examples: 'install, run test' },
  node: { key: 'node', examples: 'script.js, --version' },
  cargo: { key: 'cargo', examples: 'test, build, run' },
  ls: { key: 'ls', examples: '-la, -R' },
  cat: { key: 'cat', examples: 'file.txt' },
  grep: { key: 'grep', examples: '-rn pattern path' },
  rg: { key: 'rg', examples: 'pattern path' },
  find: { key: 'find', examples: '. -name “*.rs”' },
  sed: { key: 'sed', examples: '-i “s/a/b/” file' },
  awk: { key: 'awk', examples: '“{print $1}”' },
  make: { key: 'make', examples: 'test, build' },
  pytest: { key: 'pytest', examples: '-q tests/' },
  docker: { key: 'docker', examples: 'ps, build, run' },
  kubectl: { key: 'kubectl', examples: 'get pods, logs' },
  bash: { key: 'bash', examples: '-c “…”' },
  sh: { key: 'bash', examples: '-c “…”' },
  curl: { key: 'curl', examples: '-s URL' },
  wget: { key: 'wget', examples: 'URL' },
  ssh: { key: 'ssh', examples: 'user@host' },
  opencode: { key: 'agentRuntime', examples: 'run …' },
  '.opencode': { key: 'agentRuntime', examples: 'run …' },
  claude: { key: 'agentRuntime', examples: 'run …' },
  codex: { key: 'agentRuntime', examples: 'run …' },
  xiaoo: { key: 'agentRuntime', examples: 'run …' },
};

const BEHAVIOR_NODE_KEYS = {
  file: 'file',
  command: 'command',
  llm: 'llm',
  tool: 'tool',
  network: 'network',
  process: 'process',
  agent: 'agent',
  enforcement: 'enforcement',
  other: 'other',
};

const KIND_NODE_KEYS = {
  'file.read': 'fileRead',
  'file.write': 'fileWrite',
  'file.modify': 'fileModify',
  'file.bulk_read': 'fileBulkRead',
  'file.tty_io': 'fileTtyIo',
  'fs.enumerate': 'fsEnumerate',
  'process.exec': 'processExec',
  'process.exit': 'processExit',
  'process.fork_attempt': 'processForkAttempt',
  'command.invocation': 'commandInvocation',
  'llm.call': 'llmCall',
  'llm.request': 'llmRequest',
  'llm.response': 'llmResponse',
  'llm.tool_call': 'llmToolCall',
  'llm.tool_result': 'llmToolResult',
  'mcp.tool_call': 'mcpToolCall',
  'mcp.request': 'mcpRequest',
  'mcp.response': 'mcpResponse',
  'http.message': 'httpMessage',
  'websocket.message': 'websocketMessage',
  'sse.stream': 'sseStream',
  'sse.event': 'sseEvent',
  'agent.identity': 'agentIdentity',
  'agent.exit': 'agentExit',
  'agent.invocation': 'agentInvocation',
  'enforcement.decision': 'enforcementDecision',
};

function categoryHelp(category, template) {
  const known = Object.hasOwn(CATEGORY_EXAMPLES, category);
  const description = t(
    `stats.agent.fsm.nodeHelp.category.${known ? category : 'command'}`,
  );
  const examples = known ? CATEGORY_EXAMPLES[category] : '';
  return examples ? t(template, { description, examples }) : description;
}

function nodeHelp(node) {
  const id = String(node?.id ?? '');
  if (id === 'init') return t('stats.agent.fsm.nodeHelp.init');
  if (id.startsWith('cmd:') || id.startsWith('exec:')) {
    const isExec = id.startsWith('exec:');
    const token = id.slice(isExec ? 5 : 4);
    const specific = COMMAND_HELP[token];
    if (specific) {
      return t(
        isExec
          ? 'stats.agent.fsm.nodeHelp.exec'
          : 'stats.agent.fsm.nodeHelp.command',
        {
          description: t(
            `stats.agent.fsm.nodeHelp.commandHelp.${specific.key}`,
          ),
          examples: specific.examples,
        },
      );
    }
    const category = Object.hasOwn(CATEGORY_EXAMPLES, token)
      ? token
      : COMMAND_CATEGORY[token];
    if (category && Object.hasOwn(CATEGORY_EXAMPLES, category)) {
      return categoryHelp(
        category,
        isExec
          ? 'stats.agent.fsm.nodeHelp.exec'
          : 'stats.agent.fsm.nodeHelp.command',
      );
    }
    return t(
      isExec
        ? 'stats.agent.fsm.nodeHelp.execUnknown'
        : 'stats.agent.fsm.nodeHelp.commandUnknown',
      { command: token },
    );
  }
  if (id.startsWith('tool:')) {
    return t('stats.agent.fsm.nodeHelp.tool', { name: id.slice(5) });
  }
  if (id.startsWith('mcp:')) {
    return t('stats.agent.fsm.nodeHelp.mcp', { name: id.slice(4) });
  }
  if (Object.hasOwn(BEHAVIOR_NODE_KEYS, id)) {
    return t(
      `stats.agent.fsm.nodeHelp.behavior.${BEHAVIOR_NODE_KEYS[id]}`,
    );
  }
  if (Object.hasOwn(KIND_NODE_KEYS, id)) {
    return t(
      `stats.agent.fsm.nodeHelp.kindHelp.${KIND_NODE_KEYS[id]}`,
    );
  }
  return t('stats.agent.fsm.nodeHelp.kind', { kind: id });
}

function layoutAutomaton(states, transitions) {
  const width = 960;
  const height = 560;
  const cx = width / 2;
  const cy = height / 2;
  const ids = states.map((state) => state.id);
  const n = ids.length;
  const positions = new Map();
  const radius = Math.min(width, height) * 0.38;
  ids.forEach((id, index) => {
    if (id === 'init' || n === 1) {
      positions.set(id, [cx, cy]);
      return;
    }
    const angle = (2 * Math.PI * (index - 1)) / (n - 1);
    positions.set(id, [cx + radius * Math.cos(angle), cy + radius * Math.sin(angle)]);
  });
  if (n <= 1) return positions;

  const edges = transitions
    .filter((edge) => edge.source !== edge.target)
    .map((edge) => [edge.source, edge.target]);
  const k = Math.sqrt((width * height) / n) * 0.55;
  const iterations = 260;
  for (let iteration = 0; iteration < iterations; iteration++) {
    const disp = new Map(ids.map((id) => [id, [0, 0]]));
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        const a = positions.get(ids[i]);
        const b = positions.get(ids[j]);
        const dx = a[0] - b[0];
        const dy = a[1] - b[1];
        const distance = Math.hypot(dx, dy) || 0.01;
        const force = (k * k) / distance;
        disp.get(ids[i])[0] += (dx / distance) * force;
        disp.get(ids[i])[1] += (dy / distance) * force;
        disp.get(ids[j])[0] -= (dx / distance) * force;
        disp.get(ids[j])[1] -= (dy / distance) * force;
      }
    }
    edges.forEach(([source, target]) => {
      const a = positions.get(source);
      const b = positions.get(target);
      if (!a || !b) return;
      const dx = a[0] - b[0];
      const dy = a[1] - b[1];
      const distance = Math.hypot(dx, dy) || 0.01;
      const force = (distance * distance) / k;
      disp.get(source)[0] -= (dx / distance) * force;
      disp.get(source)[1] -= (dy / distance) * force;
      disp.get(target)[0] += (dx / distance) * force;
      disp.get(target)[1] += (dy / distance) * force;
    });
    const temperature = 60 * (1 - iteration / iterations) + 2;
    ids.forEach((id) => {
      if (id === 'init') return;
      const force = disp.get(id);
      const distance = Math.hypot(force[0], force[1]) || 0.01;
      const position = positions.get(id);
      position[0] += (force[0] / distance) * Math.min(distance, temperature);
      position[1] += (force[1] / distance) * Math.min(distance, temperature);
      position[0] = Math.max(40, Math.min(width - 40, position[0]));
      position[1] = Math.max(40, Math.min(height - 40, position[1]));
    });
  }
  return positions;
}

function escapeHtml(value) {
  return String(value ?? '').replace(
    /[&<>"']/g,
    (character) =>
      ({
        '&': '&amp;',
        '<': '&lt;',
        '>': '&gt;',
        '"': '&quot;',
        "'": '&#39;',
      })[character],
  );
}

function number(value) {
  return value == null ? '—' : Number(value).toLocaleString();
}

function decimal(value, digits = 2) {
  return value == null ? '—' : Number(value).toFixed(digits);
}

function percentage(value, digits = 1) {
  return value == null ? '—' : `${(Number(value) * 100).toFixed(digits)}%`;
}
</script>

<style scoped>
.behavior-panel {
  display: flex;
  flex-direction: column;
  gap: var(--ui-space-lg);
}

.behavior-panel > header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--ui-space-lg);
  margin-bottom: var(--ui-space-2xl);
}

.behavior-panel > header small {
  color: var(--ui-muted);
}

.panel-title {
  display: inline-flex;
  align-items: center;
  gap: var(--ui-space-sm);
}

.chart-card {
  min-width: 0;
  padding: var(--ui-space-lg);
  border: 1px solid var(--ui-border);
  border-radius: var(--ui-radius-md);
  background: var(--ui-surface-soft);
}

.chart-card-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--ui-space-sm);
  margin-bottom: var(--ui-space-md);
}

.behavior-actions {
  display: flex;
  gap: var(--ui-space-sm);
}

.behavior-actions button {
  min-height: var(--ui-control-height-md);
  padding: 0 var(--ui-action-padding-x);
  border: 1px solid var(--ui-border-strong);
  border-radius: var(--ui-radius-md);
  background: var(--ui-surface-strong);
  color: var(--ui-text);
  cursor: pointer;
}

.behavior-actions button:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.behavior-placeholder {
  padding: var(--ui-space-lg);
  border: 1px dashed var(--ui-border);
  border-radius: var(--ui-radius-md);
  color: var(--ui-muted);
}

.behavior-placeholder progress {
  display: block;
  width: 100%;
  margin-top: var(--ui-space-md);
}

.behavior-signal-grid {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: var(--ui-space-md);
}

.behavior-tile {
  min-width: 0;
  min-height: 104px;
  display: flex;
  flex-direction: column;
  gap: var(--ui-space-sm);
  padding: var(--ui-panel-padding);
  border: 1px solid var(--ui-border);
  border-radius: var(--ui-radius-sm);
  background: var(--ui-surface-strong);
  box-shadow: var(--ui-shadow);
}

.behavior-tile-label {
  display: flex;
  align-items: flex-start;
  gap: var(--ui-space-xs);
  color: var(--ui-muted);
  font-size: var(--ui-font-sm);
  line-height: 1.3;
}

.behavior-tile-values {
  display: flex;
  align-items: flex-end;
  gap: var(--ui-space-md);
  margin-top: auto;
}

.behavior-tile-value {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.behavior-tile-value small {
  color: var(--ui-muted);
  font-size: var(--ui-font-xs);
  line-height: 1.2;
}

.behavior-tile-value strong {
  color: var(--ui-text);
  font-size: calc(var(--ui-font-display-lg) + 4px);
  font-weight: var(--ui-weight-medium);
  line-height: var(--ui-line-height-tight);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.behavior-graph-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--ui-space-lg);
  margin-bottom: var(--ui-space-md);
  color: var(--ui-muted);
  font-size: var(--ui-font-sm);
}

.behavior-graph-meta span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}

.behavior-graph-card {
  display: flex;
  flex-direction: column;
  gap: var(--ui-space-md);
}

.behavior-toggle {
  display: inline-flex;
  align-items: center;
  gap: var(--ui-space-xs);
  color: var(--ui-muted);
  font-size: var(--ui-font-sm);
  cursor: pointer;
}

.behavior-graph-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(220px, 280px);
  gap: var(--ui-space-lg);
}

.behavior-canvas {
  height: 520px;
  min-width: 0;
}

.behavior-detail {
  min-width: 0;
  padding: var(--ui-space-lg);
  border: 1px solid var(--ui-border);
  border-radius: var(--ui-radius-md);
  background: var(--ui-surface-soft);
}

.behavior-detail h4,
.behavior-detail h5 {
  margin: 0 0 var(--ui-space-sm);
}

.behavior-detail-heading {
  display: flex;
  align-items: center;
  gap: var(--ui-space-xs);
  margin-bottom: var(--ui-space-sm);
}

.behavior-detail-heading h4 {
  margin: 0;
}

.behavior-badge {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 1px 7px;
  border: 1px solid var(--ui-border-strong);
  border-radius: var(--ui-radius-pill);
  background: var(--ui-surface-strong);
  color: var(--ui-accent);
  font-size: var(--ui-font-xs);
  font-weight: var(--ui-weight-medium);
  white-space: nowrap;
}

.behavior-detail ul {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: var(--ui-space-xs);
}

.behavior-detail li {
  display: flex;
  justify-content: space-between;
  gap: var(--ui-space-sm);
  font-size: var(--ui-font-sm);
}

.behavior-hint {
  color: var(--ui-muted);
  font-size: var(--ui-font-xs);
  margin: 0;
}

.mono {
  font-family: var(--ui-font-mono, monospace);
}

@media (max-width: 1200px) {
  .behavior-signal-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}

@media (max-width: 1000px) {
  .behavior-signal-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .behavior-graph-layout {
    grid-template-columns: minmax(0, 1fr);
  }

  .behavior-canvas {
    height: 420px;
  }
}

@media (max-width: 760px) {
  .behavior-panel > header {
    align-items: flex-start;
    flex-direction: column;
  }

  .behavior-signal-grid {
    grid-template-columns: 1fr;
  }
}
</style>
