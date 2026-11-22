// The settings window's entry (DESIGN.md §9.6): the settings window draws its own backdrop, Mica or its solid
// color, so its entry (index.html) marks the native backdrop on its root, and the page background there is
// transparent (src-tauri/tests/page_backdrop.rs checks the style rules). Browser mode's entry (browser.html) has no
// Mica and no mark. The files are read as text.
import { describe, expect, test } from 'vitest';
import browserHtml from '../browser.html?raw';
import indexHtml from '../index.html?raw';

/** The text without its HTML comments. */
function withoutHtmlComments(html: string): string {
  return html.replace(/<!--[\s\S]*?-->/g, '');
}

/** The class tokens of the document's `<html>` start tag. */
function htmlClasses(html: string): string[] {
  const tag = withoutHtmlComments(html).match(/<html\b[^>]*>/i);
  expect(tag, 'an <html> start tag').not.toBeNull();
  const value = tag?.[0].match(/\sclass\s*=\s*"([^"]*)"/i);
  return value?.[1]?.split(/\s+/).filter((token) => token !== '') ?? [];
}

describe('window backdrop', () => {
  test("the settings window's entry marks a native backdrop", () => {
    expect(htmlClasses(browserHtml), "browser mode's entry has no native backdrop").not.toContain(
      'native-backdrop',
    );
    expect(htmlClasses(indexHtml), "the settings window's entry marks a native backdrop").toContain(
      'native-backdrop',
    );
  });
});
