<script lang="ts">
  import { onMount } from 'svelte';
  import * as maplibregl from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
  import { makeMapOptions } from '@lib/maplibre-utils';

  const { lonLat }: { lonLat: [number, number] } = $props();
  let marker: maplibregl.Marker | null = null;
  const defaultZoom = 13;

  onMount(() => {
    maplibregl.setWorkerUrl(workerUrl);
    const map = new maplibregl.Map(
      makeMapOptions({
        container: 'panelMapContainer',
        center: lonLat,
        zoom: defaultZoom,
        interactive: false,
        attributionControl: false,
      }),
    )
      .addControl(new maplibregl.AttributionControl({ compact: true }))
      .addControl(new maplibregl.NavigationControl({ showZoom: true, showCompass: false }));
    marker = new maplibregl.Marker().setLngLat(lonLat).addTo(map);
    return () => {
      map.remove();
    };
  });

  $effect(() => {
    if (marker) {
      marker.setLngLat(lonLat);
      marker._map.setCenter(lonLat);
      marker._map.setZoom(defaultZoom);
    }
  });
</script>

<div class="w-[3/4] aspect-[3/2]">
  <div id="panelMapContainer" class="w-full h-full"></div>
</div>
