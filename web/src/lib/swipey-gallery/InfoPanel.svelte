<script lang="ts">
  import type { AssetId, AssetWithSpe } from '@api/myrti';
  import { dayjs } from '@lib/dayjs';
  import {
    disableGhiStreaming,
    getFileDetails,
    regenerateThumbnail,
    setAssetGeotag,
  } from '../../api/myrti';
  import { getFileDetailsResponse } from '../../api/myrti.zod';
  import Button from '@lib/ui/Button.svelte';
  import InfoPanelMap from './InfoPanelMap.svelte';
  import { Calendar, ImageIcon, Locate, MapPin, Trash2, VideoIcon } from '@lucide/svelte';
  import LocationPicker from '@lib/LocationPicker.svelte';
  import { getGalleryContext } from './context';
  import IconButton from '@lib/ui/IconButton.svelte';

  type Props = {
    asset: AssetWithSpe;
  };

  const galleryContext = getGalleryContext();
  const { asset }: Props = $props();
  const assetMetadata = $derived.by(async () => {
    const resp = await getFileDetails(asset.repFile.fileId);
    const result = getFileDetailsResponse.parse(resp.data);
    const entries: [string, unknown][] = [];
    for (const [group, groupEntry] of Object.entries(result.exiftoolOutput)) {
      if (groupEntry !== null && typeof groupEntry === 'object' && !Array.isArray(groupEntry)) {
        entries.push(...Object.entries(groupEntry));
      } else {
        entries.push([group, groupEntry]);
      }
    }
    let md = {
      entries,
      fileSize: result.exiftoolOutput.File.FileSize,
    };
    if (result.exiftoolOutput.QuickTime) {
      md.video = { duration: result.exiftoolOutput.QuickTime.Duration };
    }
    return md;
  });

  const locale = 'en-GB';
  const dateFmt = new Intl.DateTimeFormat(locale, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
  const timeFmt = new Intl.DateTimeFormat(locale, {
    timeStyle: 'long',
  });
  const weekdayFmt = new Intl.DateTimeFormat(locale, {
    weekday: 'long',
  });
  const assetDate = $derived(new Date(asset.takenDate));

  function formatByteSize(n: number): string {
    if (n >= 1 << 30) {
      return Math.round(n / (1 << 30)) + ' GiB';
    }
    if (n >= 1 << 20) {
      return Math.round(n / (1 << 20)) + ' MiB';
    }
    if (n >= 1 << 10) {
      return Math.round(n / (1 << 10)) + ' kiB';
    }
    return n + ' B';
  }
  let locationPicker: LocationPicker | null = $state(null);

  async function onLocationPicked({ lat, lon }: { lat: number; lon: number }) {
    await galleryContext.setAssetGeotag(asset.assetId, { geotagType: 'location', lat, lon });
  }

  async function onAssetPicked(assetId: AssetId) {
    await galleryContext.setAssetGeotag(asset.assetId, { geotagType: 'link', assetId });
  }
  async function onRemoveGeotagClicked() {
    await galleryContext.setAssetGeotag(asset.assetId, { geotagType: 'none' });
  }
</script>

<LocationPicker
  bind:this={locationPicker}
  assetId={asset.assetId}
  {onLocationPicked}
  {onAssetPicked}
  initialLocation={asset.geotag?.lonLat}
/>

<div class="overflow-y-scroll p-2 h-full flex flex-col gap-2">
  <div class="flex">
    {#if asset.assetType === 'image'}
      <ImageIcon class="self-top mt-1 me-2" />
    {:else}
      <VideoIcon class="self-top mt-1 me-2" />
    {/if}
    <div class="flex flex-col">
      <p class="text-lg">{asset.repFile.filename}</p>
      <p class="text-md">{asset.repFile.directory}</p>
      {#await assetMetadata then metadata}
        <p class="text-md">
          {asset.repFile.width}x{asset.repFile.height}, {formatByteSize(metadata.fileSize)}
        </p>
        {#if metadata.video}
          <p class="text-md">
            {metadata.video.duration}s
          </p>
        {:else}

        {/if}
      {/await}
    </div>
  </div>

  <div class="flex">
    <Calendar class="self-top mt-1 me-2" />
    <div class="flex flex-col">
      <p class="text-lg">{dateFmt.format(assetDate)}</p>
      <p>{timeFmt.format(assetDate)} ({weekdayFmt.format(assetDate)})</p>
    </div>
  </div>

  {#if asset.location}
    {@const loc = asset.location}
    <div class="flex">
      <MapPin class="self-top mt-1 me-2" />
      <div class="flex flex-col">
        {#if loc.name}
          <p class="text-lg max-w-full text-ellipsis line-clamp-2">
            {loc.name}
          </p>
        {/if}
        {#if loc.city}
          <p class="lg">{loc.city}</p>
        {/if}
        <p>{loc.country}</p>
      </div>
    </div>
  {/if}

  {#if asset.geotag && asset.geotag.lonLat}
    <InfoPanelMap lonLat={asset.geotag.lonLat} />
    <IconButton text="Remove geotag" onclick={() => onRemoveGeotagClicked()}>
      <Trash2 size={16} />
    </IconButton>
  {/if}
  {#if asset.geotag && asset.geotag.geotagSourceId}
    <div class="flex flex-row justify-between items-center">
      <img
        src="/api/files/{asset.geotag.geotagSourceId}/thumbnail/small/avif"
        class="w-24 border-1 border-blue-200 rounded-xl"
      />
      Geotag from {asset.geotag.geotagSourceId}
    </div>
  {:else}
    <Button
      text={asset.geotag ? 'Change location' : 'Set location'}
      onclick={() => {
        locationPicker?.open();
      }}
    />
  {/if}

  {#await assetMetadata then metadata}
    <ul class="mt-8">
      {#each metadata.entries as [key, value]}
        <li>{key}: {value}</li>
      {/each}
    </ul>
  {/await}
  <Button
    text="Regenerate thumbnails"
    onclick={async (e) => {
      e.target.disabled = true;
      try {
        await regenerateThumbnail({ fileIds: [asset.repFile.fileId] });
      } finally {
        e.target.disabled = false;
      }
    }}
  />
  {#if asset.assetType === 'video'}
    <Button
      text="Video doesn't play right"
      onclick={async (e) => {
        e.target.disabled = true;
        try {
          await disableGhiStreaming({ fileIds: [asset.repFile.fileId] });
        } finally {
          e.target.disabled = false;
        }
      }}
    />
  {/if}
</div>
