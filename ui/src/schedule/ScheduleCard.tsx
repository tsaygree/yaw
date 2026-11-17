import { createEffect, createSignal, createUniqueId, type JSX, onCleanup, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Theme } from '../contract/generated/Theme';
import { Moon, Sun } from '../controls/icons';
import { createScheduleEdit } from './edit';
import { PauseIcon } from './icons';
import { PauseMenu } from './PauseMenu';
import { Timeline } from './ScheduleTimeline';
import { TimeField } from './TimeField';
import { hint, parseTime } from './time';

export function ScheduleCard(props: { snapshot: Snapshot; send: Backend['send']; children?: JSX.Element }) {
  const id = createUniqueId();
  const [revision, setRevision] = createSignal(0);
  const starts = () => props.snapshot.config.schedule;
  const edit = createScheduleEdit({
    light: parseTime(starts().lightStart) ?? 0,
    dark: parseTime(starts().darkStart) ?? 0,
    send: (command) => props.send(command),
    onChange: () => setRevision((value) => value + 1),
  });
  createEffect(() => {
    edit.sync(parseTime(starts().lightStart) ?? 0, parseTime(starts().darkStart) ?? 0);
  });
  onCleanup(() => edit.dispose());
  const refusal = () => {
    revision();
    return edit.refusal();
  };
  const line = () => hint(refusal());
  const describedBy = (theme: Theme) => (refusal()?.theme === theme ? `${id}-hint` : undefined);
  let light: HTMLInputElement | undefined;
  let dark: HTMLInputElement | undefined;
  const finishTyping = () => {
    const active = document.activeElement;
    if (active === light || active === dark) (active as HTMLInputElement).blur();
  };
  return (
    <section class="card sched">
      <div class="sched-head">
        <div class="grow">
          <h2 class="h2">Schedule</h2>
          <p class="status" classList={{ paused: props.snapshot.status.paused }}>
            <Show when={props.snapshot.status.paused}>
              <PauseIcon />
            </Show>
            <span class="status-text">{props.snapshot.status.text}</span>
          </p>
          {props.children}
        </div>
        <PauseMenu
          paused={props.snapshot.status.paused}
          onPause={(kind) => {
            void props.send({ type: 'pause', kind }).catch(() => {});
          }}
          onResume={() => {
            void props.send({ type: 'resume' }).catch(() => {});
          }}
        />
      </div>
      <Timeline
        edit={edit}
        revision={revision()}
        time={props.snapshot.time}
        paused={props.snapshot.status.paused}
        finishTyping={finishTyping}
      />
      <div class="sched-foot">
        <label class="inline" for={`${id}-light`}>
          <Sun />
          Light starts at
          <TimeField
            id={`${id}-light`}
            theme="light"
            edit={edit}
            revision={revision()}
            describedBy={describedBy('light')}
            ref={(input) => {
              light = input;
            }}
          />
        </label>
        <span
          id={`${id}-hint`}
          class="small"
          classList={{ muted: !line().warn, warn: line().warn }}
          aria-live="polite"
        >
          {line().text}
        </span>
        <label class="inline" for={`${id}-dark`}>
          <Moon />
          Dark starts at
          <TimeField
            id={`${id}-dark`}
            theme="dark"
            edit={edit}
            revision={revision()}
            describedBy={describedBy('dark')}
            ref={(input) => {
              dark = input;
            }}
          />
        </label>
      </div>
    </section>
  );
}
