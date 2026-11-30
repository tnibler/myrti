<script lang="ts">
  import { intl } from '@lib/i18next';
  import {
    createTimeline,
    type ITimelineGrid,
    type TimelineOptions,
    type TimelineSource,
  } from './timeline.svelte';
  import TimelineGrid from './TimelineGrid.svelte';
  import { X } from '@lucide/svelte';

  const { dataSource, onCloseClicked }: { dataSource: TimelineSource, onCloseClicked: () => void } = $props();
  let timelineScrollWrapper = $state(null);
  let openedAssetId = $state(null);
  const layoutConfig: TimelineOptions = $derived({
    targetRowHeight: 200,
    headerHeight: 50,
    segmentMargin: 16,
    boxSpacing: 4,
    loadWithinMargin: 500,
  });
  const timeline: ITimelineGrid = createTimeline(layoutConfig, dataSource);
</script>

<div class="flex flex-row items-center justify-between ">
  <div>
    {timeline.totalNumAssets} items
  </div>
  <button
    class="p-1 hover:bg-gray-200 rounded-full"
    title={intl('close')}
    onclick={onCloseClicked}
  >
    <X  />
  </button>
</div>
<div class="min-h-0 h-full max-h-full w-full">
  <TimelineGrid {timeline} {openedAssetId} bind:scrollWrapper={timelineScrollWrapper} />
</div>
