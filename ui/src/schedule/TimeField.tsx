import type { Theme } from '../contract/generated/Theme';
import type { ScheduleEdit } from './edit';
import { PROBLEM_TEXT } from './time';

export function TimeField(props: {
  id: string;
  theme: Theme;
  edit: ScheduleEdit;
  revision: number;
  /** The id of the line that says why this field's typed time was refused, while it does. */
  describedBy?: string | undefined;
  ref(input: HTMLInputElement): void;
}) {
  const text = () => {
    props.revision;
    return props.edit.text(props.theme);
  };
  const problem = () => {
    props.revision;
    return props.edit.problem(props.theme);
  };
  return (
    <input
      id={props.id}
      ref={props.ref}
      type="text"
      class="field time"
      maxlength="5"
      spellcheck={false}
      autocomplete="off"
      value={text()}
      aria-invalid={problem() ? 'true' : 'false'}
      aria-describedby={props.describedBy}
      title={problem() ? PROBLEM_TEXT[problem() ?? 'format'] : undefined}
      onInput={(event) => props.edit.type(props.theme, event.currentTarget.value)}
      onBlur={() => props.edit.release(props.theme)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') {
          event.preventDefault();
          props.edit.release(props.theme);
        } else if (event.key === 'Escape') {
          event.preventDefault();
          props.edit.cancel(props.theme);
        }
      }}
    />
  );
}
