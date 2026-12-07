<script lang="ts">
  import Main from './pages/Main.svelte';
  import ListAlbums from './pages/ListAlbums.svelte';
  import { path, resolve, params } from 'elegua';
  import MainLayout from '@lib/MainLayout.svelte';
  import AlbumDetail from './pages/album-detail/AlbumDetail.svelte';
  import WorldMap from './pages/WorldMap.svelte';
  import Settings from './pages/settings/Settings.svelte';
</script>

{#if resolve($path, '/') || resolve($path, '/timeline/:id')}
  <Main openedAssetId={$params['id'] ?? null} />
{:else if $path === '/albums'}
  {#snippet listAlbums()}
    <ListAlbums />
  {/snippet}
  <MainLayout content={listAlbums} showAppBarOverride={false} activeSideBarEntry="albums" />
{:else if resolve($path, '/albums/:id')}
  <AlbumDetail albumId={$params['id']} />
{:else if resolve($path, '/map') || resolve($path, '/map/gallery/:id') }
  {#snippet worldMap()}
    <WorldMap openedAssetId={$params['id'] ?? null} />
  {/snippet}
  <MainLayout content={worldMap} showAppBarOverride={false} activeSideBarEntry="map" />
{:else if resolve($path, '/settings')}
  <Settings />
{/if}
