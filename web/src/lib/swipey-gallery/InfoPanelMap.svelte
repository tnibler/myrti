<script lang="ts">
  import { onMount } from 'svelte';
  import * as maplibregl from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
  import { makeMapOptions } from '@lib/maplibre-utils';

  const { lonLat }: { lonLat: [number, number] } = $props();

  onMount(() => {
    maplibregl.setWorkerUrl(workerUrl);
    const map = new maplibregl.Map(
      makeMapOptions({
        container: 'panelMapContainer',
        center: lonLat,
        zoom: 13,
        interactive: false,
        attributionControl: false,
      }),
    )
      .addControl(new maplibregl.AttributionControl({ compact: true }))
      .addControl(new maplibregl.NavigationControl({ showZoom: true, showCompass: false }));
    new maplibregl.Marker().setLngLat(lonLat).addTo(map);
    return () => {
      map.remove();
    };
  });
  $inspect(lonLat);
</script>

<div class="w-[3/4] aspect-[3/2]">
  <div id="panelMapContainer" class="w-full h-full"></div>
</div>
