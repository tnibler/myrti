import type {
  Map,
  MapEventType,
  MapLayerEventType,
  Subscription,
  Listener,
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

