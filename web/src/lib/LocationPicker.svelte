<script lang="ts">
  import * as R from 'remeda';
  import * as maplibregl from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
  import { onMount } from 'svelte';
  import { intl } from './i18next';
  import Button from '@lib/ui/Button.svelte';
  import { createMapListener, makeMapOptions } from './maplibre-utils';
  import type { AssetId } from '@api/myrti';
  import Marker from './map/Marker.svelte';

  type Props = {
    assetId?: AssetId | undefined;
    onLocationPicked: (result: { lat: number; lon: number }) => Promise<void>;
    onAssetPicked: (assetId: AssetId) => Promise<void>;
    initialLocation?: maplibregl.LngLatLike | undefined | null;
  };
  const {
    onLocationPicked,
    onAssetPicked,
    initialLocation,
    assetId: pickMarkerAssetId,
  }: Props = $props();

  let dialog: HTMLDialogElement | null = $state(null);
  let pickedLocation: maplibregl.LngLat | null = $state(null);
  let pickMarker: maplibregl.Marker | null = null;
  let error: unknown | null = $state(null);
  let map: maplibregl.Map | null = null;

  export function open() {
    dialog?.showModal();
  }

  export function close() {
    dialog?.close();
  }

  onMount(() => {
    maplibregl.setWorkerUrl(workerUrl);
    const map_ = new maplibregl.Map(
      makeMapOptions({
        container: 'pickerMapContainer',
        style: {
          sources: {
            assets: {
              type: 'geojson',
              data: '/api/map/assetPoints',
              cluster: true,
              clusterRadius: 30,
              clusterMaxZoom: 20,
            },
          },
        },

        center: initialLocation ?? [0, 0],
        zoom: 13,
      }),
    )
      .addControl(new maplibregl.ScaleControl())
      .addControl(new maplibregl.NavigationControl({ showCompass: false }));
    map = map_;
    const mapListener = createMapListener(map_);
    mapListener.listen('click', (e) => {
      pickedLocation = e.lngLat;
    });
    mapListener.listen('load', () => {
      if (initialLocation) {
        pickedLocation = maplibregl.LngLat.convert(initialLocation);
      }
      map_.addLayer({
        id: 'clusters',
        type: 'circle',
        source: 'assets',
        filter: ['has', 'point_count'],
        paint: {
          'circle-radius': 0,
        },
      });
    });
    mapListener.listen('move', () => updateMarkers(map_));
    mapListener.listen('moveend', () => updateMarkers(map_));
    mapListener.listen('data', (e) => {
      if (e.sourceId !== 'assets' || !e.isSourceLoaded) return;

      updateMarkers(map_);
    });
    return () => {
      mapListener.unsubscribeAll();
      map_.remove();
    };
  });

  $effect(() => {
    if (!pickedLocation || !map) {
      return;
    }
    if (pickMarker) {
      pickMarker.setLngLat(pickedLocation);
    } else {
      pickMarker = new maplibregl.Marker({ draggable: true }).setLngLat(pickedLocation).addTo(map);
    }
  });

  let markers = $state({});
  let clusterMarkers: Record<AssetId, { markerAsset: { id: AssetId }; assetIds: AssetId[] }> =
    $state({});
  async function updateMarkers(map_: maplibregl.Map) {
    const features = map_.querySourceFeatures('assets');
    const clusterSource = map_.getSource<maplibregl.GeoJSONSource>('assets');
    if (!clusterSource || clusterSource.type !== 'geojson' || !features) {
      return;
    }
    const newClusterMarkers = {};
    for (let i = 0; i < features.length; i++) {
      const props = features[i].properties;
      if (!props.cluster) {
        continue;
      }
      const leaves: { assetId: AssetId; takenDate: number; coords: [number, number] }[] = R.pipe(
        await clusterSource.getClusterLeaves(props.cluster_id, props.point_count, 0),
        R.map((f) => {
          return {
            assetId: f.properties.id.toString(),
            takenDate: f.properties.taken_date,
            coords: f.geometry.coordinates,
          };
        }),
      );
      if (!R.find(leaves, ({ assetId }) => assetId === pickMarkerAssetId)) {
        const newest = R.firstBy(leaves, (a) => -a.takenDate);
        newClusterMarkers[newest.assetId] = {
          markerAsset: newest,
          assetIds: leaves.map((a) => a.assetId),
          clusterId: props.cluster_id,
          coords: features[i].geometry.coordinates,
        };
      }
    }
    clusterMarkers = newClusterMarkers;

    const newMarkers = {};
    for (let i = 0; i < features.length; i++) {
      const coords = features[i].geometry.coordinates;
      const props = features[i].properties;
      if (props.cluster) {
        continue;
      } else if (props.id !== pickMarkerAssetId) {
        newMarkers[props.id] = { coords, ...props };
      }
    }
    markers = newMarkers;
  }

  async function onClusterClicked(marker) {
    if (!map) {
      return;
    }
    const zoom = await map
      .getSource<maplibregl.GeoJSONSource>('assets')
      .getClusterExpansionZoom(marker.clusterId);
    map.easeTo({
      center: marker.coords,
      zoom: Math.min(zoom, 14),
    });
  }

  async function onSingleMarkerClicked(marker) {
    try {
      await onAssetPicked(marker.id.toString());
      dialog?.close();
    } catch (e) {
      error = e;
    }
  }
</script>

<dialog bind:this={dialog} class="w-1/2 h-2/3 bg-transparent backdrop:bg-black/50">
  <div class="w-full h-full flex flex-col rounded-xl bg-white overflow-hidden">
    <div
      class="flex flex-row justify-between items-baseline px-5 py-5 border-solid border-gray-200 border-b"
    >
      <p class="font-medium text-xl">Set location</p>
      {#if error}
        <p class="text-rose-600">
          {error instanceof Error ? error.message : error}
        </p>
      {/if}
    </div>

    <div
      id="pickerMapContainer"
      class="relative flex-[2_1_0%] min-w-0 min-h-0 overflow-hidden"
    ></div>
    {#snippet markerSnipped(id, nCluster)}
      <div class="relative hover:scale-[1.33] transition-transform duration-150 hover:z-1000">
        {#if nCluster && nCluster > 1}
          <div
            style:left="75%"
            style:top="-5%"
            class="absolute bg-blue-300 rounded-full flex items-center justify-center size-8 text-md"
          >
            {nCluster}
          </div>
        {/if}
        <img
          src="/api/files/{id}/thumbnail/small/avif"
          class="w-[75px] border-2 border-blue-200 hover:border-blue-300 rounded-xl"
        />
      </div>
    {/snippet}
    {#each Object.entries(markers) as [id, marker] (id)}
      <Marker
        {map}
        class="hover:z-10 cursor-pointer"
        lnglat={marker.coords}
        onclick={(e) => {
          e.originalEvent.preventDefault();
          e.originalEvent.stopPropagation();
          onSingleMarkerClicked(marker);
        }}>{#snippet content()}{@render markerSnipped(id)}{/snippet}</Marker
      >
    {/each}
    {#each Object.entries(clusterMarkers) as [id, marker] (id)}
      <Marker
        {map}
        class={'hover:z-10'}
        lnglat={marker.coords}
        onclick={() => {
          onClusterClicked(marker);
        }}>{#snippet content()}{@render markerSnipped(id, marker.assetIds.length)}{/snippet}</Marker
      >
    {/each}

    <div
      class="flex flex-row justify-between items-baseline px-5 py-5 border-solid border-gray-200 border-b"
    >
      <Button text={intl('close')} onclick={() => dialog?.close()} />
      <Button
        disabled={!pickedLocation}
        text={intl('ok')}
        onclick={async () => {
          if (!pickedLocation) {
            return;
          }
          try {
            await onLocationPicked({ lat: pickedLocation.lat, lon: pickedLocation.lng });
            dialog?.close();
          } catch (e) {
            error = e;
          }
        }}
      />
    </div>
  </div>
</dialog>
