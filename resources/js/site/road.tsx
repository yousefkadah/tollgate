import { createRoot } from 'react-dom/client';

import { Sample } from './Sample';
import styles from './road.css?inline';

/* The road of one task on the website: the app's own, in a part of the page the page's styles don't reach. */

const sheet = new CSSStyleSheet();
sheet.replaceSync(styles);
// What the utilities build on is registered for the whole page: a shadow root's own `@property` counts for nothing.
const properties = new CSSStyleSheet();
for (const rule of sheet.cssRules) {
    if (rule instanceof CSSPropertyRule) properties.insertRule(rule.cssText);
}
document.adoptedStyleSheets = [...document.adoptedStyleSheets, properties];

const root = document.getElementById('road')!.attachShadow({ mode: 'open' });
root.adoptedStyleSheets = [sheet];
const box = document.createElement('div');
root.append(box);
createRoot(box).render(<Sample />);
