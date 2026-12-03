import { createSignal } from 'solid-js';
import { Button } from '../controls/Button';
import { Dropdown } from '../controls/Dropdown';
import { NumberInput } from '../controls/NumberInput';
import type { Choice } from '../controls/Segmented';
import { Segmented } from '../controls/Segmented';
import { Toggle } from '../controls/Toggle';
import { PauseMenu } from '../schedule/PauseMenu';

// Browser mode only (browser.html?page=controls): every base control on one page for the visual check
// (DESIGN.md §4.7, §9.6). Local signals stand in for the snapshot; there is no backend here.

type Background = 'none' | 'picture' | 'color';
type Kind = 'single' | 'slideshow';
type Fit = 'fill' | 'fit' | 'stretch' | 'tile' | 'center' | 'span';

const BACKGROUNDS: readonly Choice<Background>[] = [
  { value: 'none', label: "Don't change" },
  { value: 'picture', label: 'Picture' },
  { value: 'color', label: 'Color' },
];
const KINDS: readonly Choice<Kind>[] = [
  { value: 'single', label: 'Single' },
  { value: 'slideshow', label: 'Slideshow' },
];
const FITS: readonly Choice<Fit>[] = [
  { value: 'fill', label: 'Fill' },
  { value: 'fit', label: 'Fit' },
  { value: 'stretch', label: 'Stretch' },
  { value: 'tile', label: 'Tile' },
  { value: 'center', label: 'Center' },
  {
    value: 'span',
    label: 'Span',
    hint: 'Needs every connected display to use these settings',
    disabled: true,
  },
];

export function ControlsPage() {
  const [background, setBackground] = createSignal<Background>('picture');
  const [kind, setKind] = createSignal<Kind>('slideshow');
  const [fitValue, setFitValue] = createSignal<Fit>('fill');
  const [openFit, setOpenFit] = createSignal<Fit>('fill');
  const [minutes, setMinutes] = createSignal(30);
  const [shuffle, setShuffle] = createSignal(false);
  const [startWithWindows, setStartWithWindows] = createSignal(true);
  return (
    <main class="window" data-page="controls">
      <div class="content">
        <section class="card controls-card">
          <h2 class="h2">Base controls</h2>
          <div class="rows">
            <div class="row">
              <div class="lbl">Background</div>
              <div>
                <Segmented
                  options={BACKGROUNDS}
                  value={background()}
                  onChange={setBackground}
                  label="Background"
                />
              </div>
            </div>
            <div class="row">
              <div class="lbl">Type</div>
              <div>
                <Segmented options={KINDS} value={kind()} onChange={setKind} label="Type" />
              </div>
            </div>
            <div class="row">
              <div class="lbl">Fit</div>
              <div>
                <Dropdown options={FITS} value={fitValue()} onChange={setFitValue} label="Fit" />
              </div>
            </div>
            <div class="row">
              <div class="lbl">Disabled</div>
              <div>
                <Dropdown options={FITS} value="fill" onChange={() => {}} label="Fit, disabled" disabled />
              </div>
            </div>
            <div class="row">
              <div class="lbl">Change every</div>
              <div class="inline wrap">
                <NumberInput
                  value={minutes()}
                  min={1}
                  max={1440}
                  label="Change every"
                  onCommit={(value) => {
                    setMinutes(value);
                  }}
                />
                <span class="muted">minutes</span>
                <span class="gap" />
                <span class="muted">Shuffle</span>
                <Toggle checked={shuffle()} onChange={setShuffle} label="Shuffle" />
              </div>
            </div>
            <div class="row full">
              <span class="inline">
                <span>Start with Windows</span>
                <Toggle
                  checked={startWithWindows()}
                  onChange={setStartWithWindows}
                  label="Start with Windows"
                  stateText
                />
              </span>
            </div>
            <div class="row full">
              <div class="inline wrap">
                <Button>Browse…</Button>
                <Button small>Switch to Dark now</Button>
                <Button small disabled>
                  On the desktop now
                </Button>
                <Button accent>Resume</Button>
              </div>
            </div>
          </div>
        </section>
        <section class="card controls-card">
          <div class="sched-head">
            <div class="grow">
              <h2 class="h2">Open pause menu</h2>
            </div>
            <PauseMenu paused={false} onPause={() => {}} onResume={() => {}} defaultOpen />
          </div>
        </section>
        <section class="card controls-card">
          <h2 class="h2">Open dropdown</h2>
          <div class="rows">
            <div class="row">
              <div class="lbl">Fit</div>
              <div>
                <Dropdown
                  options={FITS}
                  value={openFit()}
                  onChange={setOpenFit}
                  label="Fit, open"
                  defaultOpen
                />
              </div>
            </div>
          </div>
        </section>
      </div>
    </main>
  );
}
