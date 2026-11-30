<script lang="ts">
  import maplibregl from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import { Protocol } from 'pmtiles';
  import { onMount } from 'svelte';
  import { layers, namedFlavor } from '@protomaps/basemaps';
  import AssetMarker from '@lib/map/AssetMarker.svelte';
  import Marker from '@lib/map/Marker.svelte';
  import * as R from 'remeda';
  import { getSectionsInGeoBbox, getSegmentsInGeoBbox, type AssetId } from '@api/myrti';
  import TimelineGridHolder from '@lib/timeline-grid/TimelineGridHolder.svelte';

  let markers = $state({});
  let clusterMarkers: Record<AssetId, { markerAsset: { id: AssetId } }> = $state({});
  let map: maplibregl.Map | null = $state(null);

  let isTimelineOpen = $state(false);
  let timelineBbox = $state(null);

  const maxZoom = 12;
  onMount(() => {
    let protocol = new Protocol();
    maplibregl.addProtocol('pmtiles', protocol.tile);
    map = new maplibregl.Map({
      container: 'mapContainer', // container id
      style: {
        version: 8,
        glyphs: 'https://protomaps.github.io/basemaps-assets/fonts/{fontstack}/{range}.pbf',
        sprite: 'https://protomaps.github.io/basemaps-assets/sprites/v4/light',
        sources: {
          protomaps: {
            type: 'vector',
            url: `pmtiles:///static/map.pmtiles`,
            attribution:
              '<a href="https://protomaps.com">Protomaps</a> © <a href="https://openstreetmap.org">OpenStreetMap</a>',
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
    map.on('load', () => {
      map.addLayer({
        id: 'clusters',
        type: 'circle',
        source: 'assets',
        filter: ['has', 'point_count'],
        paint: {
          'circle-radius': 0,
        },
      });
    });

    function updateMarkers() {
      const features = map.querySourceFeatures('assets');

      const clusterSource = map.getSource('assets');
      const newClusterMarkers = {};
      (async () => {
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
      })().then(() => {
        clusterMarkers = newClusterMarkers;
      });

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

    map.on('moveend', (e) => {
      const bounds = map.getBounds();
      timelineBbox = {
        lonMin: bounds.getWest(),
        lonMax: bounds.getEast(),
        latMin: bounds.getSouth(),
        latMax: bounds.getNorth(),
      };
    });

    map.on('data', (e) => {
      if (e.sourceId !== 'assets' || !e.isSourceLoaded) return;

      map.on('move', updateMarkers);
      map.on('moveend', updateMarkers);
      updateMarkers();
    });

    map.on('click', 'clusters', function (e) {
    console.log(e.point)
      const features = map.queryRenderedFeatures(e.point, { layers: ['clusters'] });
      const clusterId = features[0].properties.cluster_id;
      const point_count = features[0].properties.point_count;
      const clusterSource = map.getSource('assets');
    });
  });

  const dataSource = $derived(
    timelineBbox !== null
      ? {
          getSections: () => getSectionsInGeoBbox(timelineBbox),
          getSegmentsInSection: (sectionId: string) =>
            getSegmentsInGeoBbox(sectionId, timelineBbox),
        }
      : null,
  );

  async function onClusterClicked(marker) {
    timelineBbox = marker.bbox;
    isTimelineOpen = true;

    const zoom = await map.getSource('assets').getClusterExpansionZoom(marker.clusterId);
    map.easeTo({
      center: marker.coords,
      zoom: Math.min(zoom, maxZoom),
    });
  }

  function onSingleMarkerClicked(marker) {
    isTimelineOpen = true;
  }
</script>

<div class="flex flex-row h-full w-full">
  <div id="mapContainer" class="h-full flex-2"></div>
  {#if isTimelineOpen && dataSource !== null}
    {#key JSON.stringify(timelineBbox)}
      <aside class="flex flex-col max-h-full flex-1 lg:min-w-1/2 min-w-1/3 p-1">
        <TimelineGridHolder
          {dataSource}
          onCloseClicked={() => {
            isTimelineOpen = false;
          }}
        />
      </aside>
    {/key}
  {/if}
</div>

{#each Object.entries(markers) as [id, marker] (id)}
  <Marker {map} lnglat={marker.coords}>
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

<!-- <MapLibre -->
<!--   class="h-full" -->
<!--   style={{ -->
<!--     version: 8, -->
<!--     glyphs: 'https://protomaps.github.io/basemaps-assets/fonts/{fontstack}/{range}.pbf', -->
<!--     sprite: 'https://protomaps.github.io/basemaps-assets/sprites/v4/light', -->
<!--     sources: { -->
<!--       protomaps: { -->
<!--         type: 'vector', -->
<!--         url: `pmtiles://localhost:5173/map.pmtiles`, -->
<!--         attribution: -->
<!--           '<a href="https://protomaps.com">Protomaps</a> © <a href="https://openstreetmap.org">OpenStreetMap</a>', -->
<!--       }, -->
<!--       assets: { -->
<!--         type: 'geojson', -->
<!--         data: '/api/map/assetPoints', -->
<!--         cluster: true, -->
<!--         clusterRadius: 30, -->
<!--         clusterMaxZoom: 20, // Max zoom to cluster points on -->
<!--       }, -->
<!--     }, -->
<!--     layers: layers('protomaps', namedFlavor('light'), { lang: 'en' }), -->
<!--   }} -->
<!-- > -->
<!--   <VectorTileSource url="pmtiles://localhost:5173/map.pmtiles"></VectorTileSource> -->
<!-- </MapLibre> -->
