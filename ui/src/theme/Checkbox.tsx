/** A labelled checkbox that shows `props.checked`; the native checked state never runs ahead of it. */
export function Checkbox(props: { label: string; checked: boolean; onChange: (next: boolean) => void }) {
  return (
    <label class="chk">
      <input
        type="checkbox"
        checked={props.checked}
        onChange={(e) => {
          props.onChange(!props.checked);
          e.currentTarget.checked = props.checked;
        }}
      />{' '}
      {props.label}
    </label>
  );
}
