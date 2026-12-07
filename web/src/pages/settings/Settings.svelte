<script lang="ts">
  import { intl } from '@lib/i18next';
  import TranscodingRules, { type GlobRule, type RuleType } from './TranscodingRules.svelte';
  import {
    createDisableVideoTranscodingGlob,
    deleteDisableVideoTranscodingGlob,
    getDisableVideoTranscodingGlobs,
    updateDisableVideoTranscodingGlob,
  } from '@api/myrti';

  let excludeGlobs = $state<GlobRule[]>([]);
  let includeGlobs = $state<GlobRule[]>([]);

  $effect(async () => {
    const globs = (await getDisableVideoTranscodingGlobs()).data.map((g) => {
      return {
        pattern: g.pattern,
        id: g.id,
        isInclude: g.isInclude,
      };
    });
    excludeGlobs = globs.filter((g) => !g.isInclude);
    includeGlobs = globs.filter((g) => g.isInclude);
  });

  async function createRule(type: RuleType, pattern: string): Promise<GlobRule> {
    const resp = await createDisableVideoTranscodingGlob({ is_include: type === 'include', pattern, kind: 'allTranscoding' });
    return { pattern, id: resp.data };
  }

  async function updateRule(type: RuleType, id: string, pattern: string): Promise<GlobRule> {
    const resp = await updateDisableVideoTranscodingGlob(id, { pattern });
    return resp.data;
  }

  async function deleteRule(type: RuleType, id: string): Promise<void> {
    await deleteDisableVideoTranscodingGlob(id);
  }
</script>

<h3>{intl('nav.settings')}</h3>

<TranscodingRules
  bind:excludeGlobs
  bind:includeGlobs
  onCreate={createRule}
  onUpdate={updateRule}
  onDelete={deleteRule}
/>
