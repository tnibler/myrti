<script lang="ts">
  import * as maplibregl from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
  import { goto, path, url } from 'elegua';
  import { onMount } from 'svelte';
  import Marker from '@lib/map/Marker.svelte';
  import * as R from 'remeda';
  import { getMapInfo, getSectionsInGeoBbox, getSegmentsInGeoBbox, type AssetId } from '@api/myrti';
  import { setGalleryContext, type GalleryContext } from '@lib/swipey-gallery/context';
  import {
    createTimeline,
    type ITimelineGrid,
    type TimelineOptions,
  } from '@lib/timeline-grid/timeline.svelte';
  import { intl } from '@lib/i18next';
  import { BookMarkedIcon, X } from '@lucide/svelte';
  import TimelineGrid from '@lib/timeline-grid/TimelineGrid.svelte';
  import { createMapListener, makeMapOptions } from '@lib/maplibre-utils';

  let { openedAssetId = $bindable() }: { openedAssetId: AssetId | null } = $props();

  const layoutConfig: TimelineOptions = $derived({
    targetRowHeight: 200,
    headerHeight: 50,
    segmentMargin: 16,
    boxSpacing: 4,
    loadWithinMargin: 500,
  });
  let timeline: ITimelineGrid | null = null;
  const galleryContext: GalleryContext = $state({
    setAssetHidden: async (assetId) => {},
    setAssetSeriesSelection: async (assetId, isSeriesSelection) => {
      await timeline.setAssetSeriesSelection(assetId, isSeriesSelection);
    },
    setAssetGeotag: (assetId, geotag) => {
      return timeline.setAssetGeotag(assetId, geotag);
    },
  });
  setGalleryContext(galleryContext);

  let markers = $state({});
  let clusterMarkers: Record<AssetId, { markerAsset: { id: AssetId }; assetIds: AssetId[] }> =
    $state({});
  let map: maplibregl.Map | null = $state(null);

  let isTimelineOpen = $derived($url.searchParams.get('timeline') === '1');
  let timelineBbox = $state(null);
  let dataSource = $state(null);
  const mapInfo = getMapInfo();

  $effect(() => {
    if (!isTimelineOpen && openedAssetId !== null) {
      $url.searchParams.set('timeline', '1');
    }
  });

  let mapStateFrom = $state({ fromUrl: true, didSetFromUrl: false });
  $effect(() => {
    const map_ = map;
    if (!map_) {
      return;
    }
    if (mapStateFrom.fromUrl) {
      mapStateFrom.fromUrl = false;
      mapStateFrom.didSetFromUrl = false;
      const zoom = (() => {
        const parsedZoom = parseFloat($url.searchParams.get('z') ?? '');
        if (isNaN(parsedZoom) || !isFinite(parsedZoom)) {
          return null;
        }
        return Math.min(map_.getMaxZoom(), Math.max(map_.getMinZoom(), parsedZoom));
      })();
      if (zoom === null) {
        return;
      }
      const latStr = $url.searchParams.get('lat');
      const lonStr = $url.searchParams.get('lon');
      const parsedLat = parseFloat(latStr ?? '');
      const parsedLon = parseFloat(lonStr ?? '');
      if (isNaN(parsedLat) || !isFinite(parsedLat) || isNaN(parsedLon) || !isFinite(parsedLon)) {
        return;
      }

      mapStateFrom.didSetFromUrl = true;
      map_.setZoom(zoom);
      map_.setCenter([parsedLon, parsedLat]);
    }
  });

  const maxZoom = 12;
  onMount(() => {
    maplibregl.setWorkerUrl(workerUrl);
    const map_ = new maplibregl.Map(
      makeMapOptions({
        container: 'mapContainer',
        style: {
          sources: {
            assets: {
              type: 'geojson',
              data: '/api/map/assetPoints',
              cluster: true,
              clusterRadius: 30,
              clusterMaxZoom: 20, // Max zoom to cluster points on
            },
          },
        },

        center: [0, 0], // starting position [lng, lat]
        zoom: 1, // starting zoom
      }),
    )
      .addControl(new maplibregl.ScaleControl())
      .addControl(new maplibregl.NavigationControl({ showCompass: false }));
    const mapListener = createMapListener(map_);
    map = map_;
    mapListener.listen('load', () => {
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
    mapInfo.then((resp) => {
      const info = resp.data;
      if (info.assetBounds) {
        map_.fitBounds(
          [
            [info.assetBounds.lonMin, info.assetBounds.latMin],
            [info.assetBounds.lonMax, info.assetBounds.latMax],
          ],
          { padding: 100 },
        );
      }
    });

    async function updateMarkers() {
      const features = map_.querySourceFeatures('assets');
      const clusterSource = map_.getSource('assets');
      if (!clusterSource || !features) {
        return;
      }
      const newClusterMarkers = {};
      for (let i = 0; i < features.length; i++) {
        const props = features[i].properties;
        if (!props.cluster) {
          continue;
        }
        const leaves: { assetId: AssetId; takenDate: number; coords: [number, number] }[] = (
          await clusterSource.getClusterLeaves(props.cluster_id, props.point_count, 0)
        ).map((f) => {
          return {
            assetId: f.properties.id,
            takenDate: f.properties.taken_date,
            coords: f.geometry.coordinates,
          };
        });
        const newest = R.firstBy(leaves, (a) => -a.takenDate);
        newClusterMarkers[newest.assetId] = {
          markerAsset: newest,
          assetIds: leaves.map((a) => a.assetId),
          clusterId: props.cluster_id,
          coords: features[i].geometry.coordinates,
        };
      }
      clusterMarkers = newClusterMarkers;

      const newMarkers = {};
      for (let i = 0; i < features.length; i++) {
        const coords = features[i].geometry.coordinates;
        const props = features[i].properties;
        if (props.cluster) {
          continue;
        } else {
          newMarkers[props.id] = { coords, ...props };
        }
      }
      markers = newMarkers;
    }

    mapListener.listen('moveend', (e) => {
      if (mapStateFrom.didSetFromUrl) {
        mapStateFrom.didSetFromUrl = false;
      } else if (!mapStateFrom.fromUrl) {
        const zoom = map_.getZoom();
        const center = map_.getCenter();
        $url.searchParams.set('z', `${zoom}`);
        $url.searchParams.set('lat', `${center.lat}`);
        $url.searchParams.set('lon', `${center.lng}`);
        goto($url);
        mapStateFrom.fromUrl = false;
      }
      const bounds = map_.getBounds();

      const normalize = (lon) => ((((lon + 180) % 360) + 360) % 360) - 180;
      timelineBbox = {
        latMin: bounds.getSouth(),
        latMax: bounds.getNorth(),
        lonMin: normalize(bounds.getWest()),
        lonMax: normalize(bounds.getEast()),
      };
    });

    mapListener.listen('move', updateMarkers);
    mapListener.listen('moveend', updateMarkers);
    mapListener.listen('data', (e) => {
      if (e.sourceId !== 'assets' || !e.isSourceLoaded) return;

      updateMarkers();
    });
    return () => {
      mapListener.unsubscribeAll();
      map_.remove();
    };
  });

  $effect(() => {
    if (timelineBbox === null) {
      return;
    }
    const ds = {
      bbox: timelineBbox,
      getSections: (opts) => getSectionsInGeoBbox(timelineBbox, opts),
      getSegmentsInSection: (sectionId: string, opts) =>
        getSegmentsInGeoBbox(sectionId, timelineBbox, opts),
    };
    if (!isTimelineOpen) {
      return;
    }
    if (timeline === null) {
      timeline = createTimeline(layoutConfig, ds);
    } else if (R.isDeepEqual(timelineBbox, dataSource?.bbox)) {
      return;
    } else {
      timeline.reload(ds);
    }
    dataSource = ds;
  });
  $effect(() => {
    if (!isTimelineOpen) {
      timelineBbox = null;
    }
  });

  async function onClusterClicked(marker) {
    timelineBbox = marker.bbox;
    $url.searchParams.set('timeline', '1');

    const zoom = await map.getSource('assets').getClusterExpansionZoom(marker.clusterId);
    map.easeTo({
      center: marker.coords,
      zoom: Math.min(zoom, maxZoom),
    });
  }

  function onSingleMarkerClicked(marker) {
    $url.searchParams.set('timeline', '1');
  }
  let timelineScrollWrapper: HTMLElement | null = $state(null);
</script>

<div class="flex flex-row w-full h-full min-h-0 min-w-0 overflow-hidden">
  <div id="mapContainer" class="relative flex-[2_1_0%] min-w-0 min-h-0 overflow-hidden"></div>

  {#if isTimelineOpen && dataSource !== null}
    <aside class="flex flex-col flex-1 min-w-0 min-h-0 lg:min-w-1/2 min-w-1/3 p-1 overflow-hidden">
      <div class="flex flex-row items-center justify-between shrink-0">
        <div>{timeline.totalNumAssets} items</div>
        <button
          class="p-1 hover:bg-gray-200 rounded-full"
          title={intl('close')}
          onclick={() => {
            $url.searchParams.delete('timeline');
          }}
        >
          <X />
        </button>
      </div>

      <div class="flex-1 min-h-0 min-w-0 overflow-hidden">
        <TimelineGrid
          {timeline}
          {openedAssetId}
          bind:scrollWrapper={timelineScrollWrapper}
          urlForAsset={(id) => `/map/gallery/${id}`}
          closeGallery={() => {
            $path = '/map';
          }}
        />
      </div>
    </aside>
  {/if}
</div>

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
    class={'hover:z-10'}
    lnglat={marker.coords}
    onclick={() => {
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
