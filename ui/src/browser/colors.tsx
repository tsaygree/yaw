import { createSignal, Show } from 'solid-js';
import { App } from '../App';
import { ColorPicker } from '../colors/ColorPicker';
import normal from '../contract/fixtures/normal.json';
import type { Snapshot } from '../contract/generated/Snapshot';
import { createFakeBackend } from './fake-backend';
export function ColorsPage(props: { picker: boolean }) {
  const snapshot = structuredClone(normal) as Snapshot;
  snapshot.config.light.background.source = 'color';
  snapshot.config.light.background.mode = 'single';
  snapshot.config.light.background.color.value = '#D6ECFF';
  snapshot.config.recentColors = ['#2B2B40', '#0B3D2E', '#FFB900'];
  snapshot.light.current = { kind: 'color', value: '#D6ECFF' };
  const backend = createFakeBackend(snapshot);
  const [open, setOpen] = createSignal(props.picker);
  return (
    <>
      <App backend={backend} />
      <Show when={open()}>
        <ColorPicker
          start="#D6ECFF"
          action="done"
          defaultMore
          onDone={() => setOpen(false)}
          onCancel={() => setOpen(false)}
        />
      </Show>
    </>
  );
}
