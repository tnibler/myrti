import { createContext } from 'svelte';

export type GalleryContext = {
  setAssetHidden: (assetId: string) => Promise<void>;
  setAssetSeriesSelection: (assetId: string, isSeriesSelection: boolean) => Promise<void>;
  setAssetGeotag: (assetId: string, location: { geotagType: 'location', lon: number, lat: number; } | { geotagType: 'link', assetId: AssetId; } | { geotagType: 'none'; }) => Promise<void>;
};

export const [getGalleryContext, setGalleryContext] = createContext<GalleryContext>();
