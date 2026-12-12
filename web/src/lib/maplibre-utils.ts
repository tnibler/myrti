import { layers, namedFlavor } from '@protomaps/basemaps';
import type {
  Map,
  MapEventType,
  MapLayerEventType,
  Subscription,
  Listener,
  MapOptions,
  StyleSpecification,
  SourceSpecification,
} from 'maplibre-gl';

export function createMapListener(map: Map) {
  const subscriptions: Subscription[] = [];

  function listen<T extends keyof MapLayerEventType>(
    type: T,
    layer: string,
    listener: (ev: MapLayerEventType[T] & Object) => void
  ): void;

  function listen<T extends keyof MapLayerEventType>(
    type: T,
    layers: string[],
    listener: (ev: MapLayerEventType[T] & Object) => void
  ): void;

  function listen<T extends keyof MapEventType>(
    type: T,
    listener: (ev: MapEventType[T] & Object) => void
  ): void;

  function listen(
    type: keyof MapEventType | string,
    ...args: any[]
  ): void {
    subscriptions.push(
      (map.on as (...args: any[]) => Subscription)(type, ...args)
    );
  }

  function unsubscribeAll() {
    subscriptions.forEach(s => s.unsubscribe());
    subscriptions.length = 0;
  }

  return { listen, unsubscribeAll, subscriptions };
}

type MakeMapOptionsArg = Partial<Omit<MapOptions, 'style'> & { style: { [K in keyof StyleSpecification]?: StyleSpecification[K]; }; }>;

type MakeMapOptions<T extends MakeMapOptionsArg> =
  Omit<T, 'style'> & {
    style: MapOptions['style'];
  };

export function makeMapOptions<const T extends MakeMapOptionsArg>(
  opts: T,
  lang = 'en'
): MakeMapOptions<T> {
  const style: string | StyleSpecification = (() => {
    if (typeof opts.style === "string") {
      return opts.style;
    }
    const sources: { [_: string]: SourceSpecification; } = {
      protomaps: {
        type: 'vector',
        url: '/api/map/tiles',
        attribution:
          '<a href="https://protomaps.com">Protomaps</a> © <a href="https://openstreetmap.org">OpenStreetMap</a>',
        sparse: true,
      },
      ...(opts.style?.sources ?? {})
    };
    return {
      version: 8,
      glyphs: 'https://protomaps.github.io/basemaps-assets/fonts/{fontstack}/{range}.pbf',
      sprite: 'https://protomaps.github.io/basemaps-assets/sprites/v4/light',
      layers: layers('protomaps', namedFlavor('light'), { lang }),
      ...(opts.style ?? {}),
      sources,
    };
  })();
  return {
    rollEnabled: false,
    dragRotate: false,
    pitchWithRotate: false,
    pitch: 0,
    minPitch: 0,
    maxPitch: 0,
    ...opts,
    style
  } as MakeMapOptions<T>;
}
