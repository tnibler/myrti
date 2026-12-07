<script lang="ts">
  import {
    Plus,
    Trash2,
    Check,
    X,
    Pencil,
    FolderMinus,
    FolderPlus,
    LoaderCircle,
  } from '@lucide/svelte';

  export type RuleType = 'exclude' | 'include';

  export type GlobRule = {
    id: string;
    pattern: string;
  };

  type CreateState = {
    ruleType: RuleType;
    pattern: string;
    isPending: boolean;
    error?: any | undefined;
  };

  type ModifyState = {
    ruleType: RuleType;
    id: string;
    isPending: boolean;
    error?: any | undefined;
  } & ({ state: 'editing'; pattern: string } | { state: 'deleting' });

  type Props = {
    excludeGlobs?: GlobRule[];
    includeGlobs?: GlobRule[];

    onCreate: (type: RuleType, pattern: string) => Promise<GlobRule>;
    onUpdate: (type: RuleType, id: string, pattern: string) => Promise<GlobRule>;
    onDelete: (type: RuleType, id: string) => Promise<void>;
  };

  let {
    excludeGlobs = $bindable([]),
    includeGlobs = $bindable([]),
    onCreate,
    onUpdate,
    onDelete,
  }: Props = $props();

  let createOp: CreateState | null = $state(null);
  let modifyOps: Record<string, ModifyState> = $state({});

  function getRules(type: RuleType) {
    return type === 'exclude' ? excludeGlobs : includeGlobs;
  }

  function setRules(type: RuleType, rules: GlobRule[]) {
    if (type === 'exclude') {
      excludeGlobs = rules;
    } else {
      includeGlobs = rules;
    }
  }

  function startEdit(ruleType: RuleType, rule: GlobRule) {
    const existing = modifyOps[rule.id];
    if (existing && existing.state === 'editing' && existing.error) {
      existing.error = undefined;
    } else if (existing) {
      return;
    }
    modifyOps[rule.id] = {
      state: 'editing',
      ruleType: ruleType,
      id: rule.id,
      pattern: rule.pattern,
      isPending: false,
    };
  }

  function cancelEdit(op: ModifyState & { state: 'editing' }) {
    if (modifyOps[op.id]?.state === 'editing' && !modifyOps[op.id]?.isPending) {
      delete modifyOps[op.id];
    }
  }

  async function saveEdit(op: ModifyState & { state: 'editing' }) {
    if (modifyOps[op.id]?.state !== 'editing' || modifyOps[op.id]?.isPending) {
      return;
    }
    const pattern = op.pattern.trim();
    if (!pattern) {
      return;
    }

    modifyOps[op.id].isPending = true;

    try {
      const updatedRule = await onUpdate(op.ruleType, op.id, pattern);
      setRules(
        op.ruleType,
        getRules(op.ruleType).map((rule) => (rule.id === op.id ? updatedRule : rule)),
      );
      delete modifyOps[op.id];
    } catch (error) {
      modifyOps[op.id].isPending = false;
      modifyOps[op.id].error = error;
    }
  }

  async function deleteRule(ruleType: RuleType, id: string) {
    const existing = modifyOps[id];
    if (existing && existing.isPending) {
      return;
    }
    modifyOps[id] = { state: 'deleting', ruleType, id, isPending: true };
    try {
      await onDelete(ruleType, id);

      setRules(
        ruleType,
        getRules(ruleType).filter((rule) => rule.id !== id),
      );
      delete modifyOps[id];
    } catch (error) {
      modifyOps[id].isPending = false;
      modifyOps[id].error = error;
    }
  }

  function startAdd(ruleType: RuleType) {
    createOp = { ruleType, pattern: '', isPending: false };
  }

  function cancelAdd() {
    createOp = null;
  }

  async function addRule() {
    if (!createOp || createOp.isPending) {
      return;
    }
    const pattern = createOp.pattern.trim();
    if (!pattern.trim()) {
      return;
    }

    const ruleType = createOp.ruleType;
    createOp.pattern = pattern;
    createOp.isPending = true;
    createOp.error = undefined;
    try {
      const createdRule = await onCreate(ruleType, pattern);
      setRules(ruleType, [...getRules(ruleType), createdRule]);
      createOp = null;
    } catch (error) {
      createOp = { ruleType, pattern, isPending: false, error };
    }
  }

  function onCreateKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      addRule();
    } else if (event.key === 'Escape') {
      cancelAdd();
    }
  }

  function onEditKeydown(event: KeyboardEvent, op: ModifyState & { state: 'editing' }) {
    if (event.key === 'Enter') {
      event.preventDefault();
      saveEdit(op);
    } else if (event.key === 'Escape') {
      cancelEdit(op);
    }
  }
</script>

<div class="mx-auto w-full max-w-3xl space-y-2">
  <h2 class="text-xl font-semibold">Disable Video Transcoding for Files</h2>

  {#each [{ type: 'exclude' as RuleType, title: 'Exclude patterns', icon: FolderMinus, rules: excludeGlobs }, { type: 'include' as RuleType, title: 'Include patterns', icon: FolderPlus, rules: includeGlobs }] as section (section.type)}
    <section class="border border-slate-200 dark:border-slate-800">
      <div class="flex items-center justify-between gap-4 border-b border-slate-200 px-4 py-3">
        <div class="flex items-center gap-2">
          <div class="flex size-9 items-center justify-center rounded-lg">
            <section.icon size={18} />
          </div>
          <div>
            <h3 class="text-md font-semibold">{section.title}</h3>
          </div>
        </div>
      </div>

      <div class="divide-y divide-slate-100">
        {#each section.rules as rule (rule.id)}
          {@const op = modifyOps[rule.id]}

          <div class="group flex min-h-14 items-center gap-3 px-4 py-2.5">
            <div class="min-w-0 flex-1">
              {#if op && op.state === 'editing'}
                <input
                  bind:value={op.pattern}
                  onkeydown={(e) => onEditKeydown(e, op)}
                  autofocus
                  disabled={op.isPending}
                  class="w-full rounded-md border border-blue-400 bg-white px-3 py-1.5 font-mono text-sm outline-none disabled:opacity-60"
                  aria-label="Edit glob pattern"
                />
              {:else}
                <code class="break-all font-mono text-sm">
                  {rule.pattern}
                </code>
              {/if}
            </div>

            {#if op && op.state === 'editing'}
              <button
                onclick={() => {
                  if (!op.isPending) saveEdit(op);
                }}
                disabled={!op.pattern.trim() || op.isPending}
                class="rounded-md p-2 hover:bg-emerald-50 disabled:opacity-40"
                aria-label="Save pattern"
              >
                {#if op.isPending}
                  <LoaderCircle size={17} class="animate-spin" />
                {:else}
                  <Check size={17} />
                {/if}
              </button>

              <button
                onclick={() => {
                  if (!op.isPending) cancelEdit(op);
                }}
                disabled={op.isPending}
                class="rounded-md p-2 disabled:opacity-40"
                aria-label="Cancel editing"
              >
                <X size={17} />
              </button>
            {:else}
              <div
                class="flex items-center sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
              >
                <button
                  onclick={() => startEdit(section.type, rule)}
                  disabled={op && op.isPending}
                  class="rounded-md p-2 hover:bg-slate-100 disabled:opacity-40"
                  aria-label="Edit pattern"
                >
                  <Pencil size={16} />
                </button>

                <button
                  onclick={() => void deleteRule(section.type, rule.id)}
                  disabled={op && op.isPending}
                  class="rounded-md p-2 hover:bg-rose-50 disabled:opacity-40"
                  aria-label="Delete pattern"
                >
                  {#if op && op.state === 'deleting'}
                    <LoaderCircle size={16} class="animate-spin" />
                  {:else}
                    <Trash2 size={16} />
                  {/if}
                </button>
              </div>
            {/if}
          </div>

          {#if op && op.error}
            <div class="px-4 pb-2 text-xs text-rose-600">
              {op.error instanceof Error ? op.error.message : op.error}
            </div>
          {/if}
        {/each}

        {#if section.rules.length === 0 && createOp?.ruleType !== section.type}
          <div class="px-4 py-8 text-center text-sm">
            No {section.type} patterns configured.
          </div>
        {/if}

        {#if createOp && createOp.ruleType === section.type}
          <div class="space-y-2 bg-blue-50/50 px-4 py-3">
            <div class="flex items-center gap-2">
              <input
                bind:value={createOp.pattern}
                onkeydown={(e) => onCreateKeydown(e)}
                disabled={createOp.isPending}
                placeholder="e.g. **/*.log"
                class="min-w-0 flex-1 rounded-md border border-blue-400 bg-white px-3 py-2 font-mono text-sm outline-none disabled:opacity-60"
                aria-label="New glob pattern"
                autofocus
              />

              <button
                onclick={() => void addRule()}
                disabled={!createOp.pattern.trim() || createOp.isPending}
                class="rounded-md bg-blue-600 p-2 text-white hover:bg-blue-700 disabled:opacity-40"
                aria-label="Add pattern"
              >
                {#if createOp.isPending}
                  <LoaderCircle size={17} class="animate-spin" />
                {:else}
                  <Check size={17} />
                {/if}
              </button>

              <button
                onclick={cancelAdd}
                disabled={createOp.isPending}
                class="rounded-md p-2 hover:bg-slate-200 disabled:opacity-40"
                aria-label="Cancel adding"
              >
                <X size={17} />
              </button>
            </div>

            {#if createOp.error}
              <p class="text-s text-rose-600">
                {createOp.error instanceof Error ? createOp.error.message : createOp.error}
              </p>
            {/if}
          </div>
        {/if}
      </div>

      {#if createOp?.ruleType !== section.type}
        <div class="border-t border-slate-200 px-4 py-3">
          <button
            onclick={() => startAdd(section.type)}
            disabled={createOp?.isPending}
            class="inline-flex items-center gap-2 text-sm font-medium text-blue-600 hover:text-blue-700 disabled:opacity-40 dark:text-blue-400"
          >
            <Plus size={16} />
            Add {section.type} pattern
          </button>
        </div>
      {/if}
    </section>
  {/each}
</div>
