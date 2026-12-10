<script lang="ts">
  import * as maplibregl from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
  import { path, url } from 'elegua';
  import { onMount } from 'svelte';
  import { layers, namedFlavor } from '@protomaps/basemaps';
  import Marker from '@lib/map/Marker.svelte';
  import * as R from 'remeda';
  import { getSectionsInGeoBbox, getSegmentsInGeoBbox, type AssetId } from '@api/myrti';
  import { setGalleryContext, type GalleryContext } from '@lib/swipey-gallery/context';
  import {
    createTimeline,
    type ITimelineGrid,
    type TimelineOptions,
  } from '@lib/timeline-grid/timeline.svelte';
  import { intl } from '@lib/i18next';
  import { X } from '@lucide/svelte';
  import TimelineGrid from '@lib/timeline-grid/TimelineGrid.svelte';
  import { createMapListener } from '@lib/maplibre-utils';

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
  });
  setGalleryContext(galleryContext);

  let markers = $state({});
  let clusterMarkers: Record<AssetId, { markerAsset: { id: AssetId } }> = $state({});
  let map: maplibregl.Map | null = $state(null);

  let isTimelineOpen = $derived($url.searchParams.get('timeline') === '1');
  let timelineBbox = $state(null);
  let dataSource = $state(null);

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
    const map_ = new maplibregl.Map({
      container: 'mapContainer', // container id
      style: {
        version: 8,
        glyphs: 'https://protomaps.github.io/basemaps-assets/fonts/{fontstack}/{range}.pbf',
        sprite: 'https://protomaps.github.io/basemaps-assets/sprites/v4/light',
        sources: {
          protomaps: {
            type: 'vector',
            url: '/api/map/tiles',
            attribution:
              '<a href="https://protomaps.com">Protomaps</a> © <a href="https://openstreetmap.org">OpenStreetMap</a>',
            sparse: true,
          },
          assets: {
            type: 'geojson',
            data: '/api/map/assetPoints',
            cluster: true,
            clusterRadius: 30,
            clusterMaxZoom: 20, // Max zoom to cluster points on
          },
        },
        layers: layers('protomaps', namedFlavor('light'), { lang: 'en' }),
      },
      center: [0, 0], // starting position [lng, lat]
      zoom: 1, // starting zoom
    });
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
        const margin = 1e-4;
        const lonMin = R.firstBy(leaves, (a) => a.coords[0]).coords[0] - margin;
        const lonMax = R.firstBy(leaves, (a) => -a.coords[0]).coords[0] + margin;
        const latMin = R.firstBy(leaves, (a) => a.coords[1]).coords[1] - margin;
        const latMax = R.firstBy(leaves, (a) => -a.coords[1]).coords[1] + margin;
        newClusterMarkers[newest.assetId] = {
          markerAsset: newest,
          bbox: { lonMin, lonMax, latMin, latMax },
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
      observer.disconnect();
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

  const observer = new ResizeObserver(() => {
    map?.resize();
  });
  function resizeObserverAction(el: HTMLElement) {
    observer.observe(el);
    return () => {
      observer.unobserve(el);
    };
  }
</script>

<div class="flex flex-row h-full w-full">
  <div id="mapContainer" class="h-full flex-2" {@attach resizeObserverAction}></div>
  {#if isTimelineOpen && dataSource !== null}
    <aside class="flex flex-col max-h-full flex-1 lg:min-w-1/2 min-w-1/3 p-1">
      <div class="flex flex-row items-center justify-between">
        <div>
          {timeline.totalNumAssets} items
        </div>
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
      <div class="min-h-0 h-full max-h-full w-full">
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

{#each Object.entries(markers) as [id, marker] (id)}
  <Marker
    {map}
    lnglat={marker.coords}
    onclick={() => {
      onSingleMarkerClicked(marker);
    }}
  >
    {#snippet content()}
      <img src="/api/files/{id}/thumbnail/small/avif" class="rounded-lg" style="width: 100px;" />
    {/snippet}
  </Marker>
{/each}
{#each Object.entries(clusterMarkers) as [id, marker] (id)}
  <Marker
    {map}
    lnglat={marker.coords}
    onclick={() => {
      onClusterClicked(marker);
    }}
  >
    {#snippet content()}
      <img src="/api/files/{id}/thumbnail/small/avif" class="rounded-lg" style="width: 100px;" />
    {/snippet}
  </Marker>
{/each}
