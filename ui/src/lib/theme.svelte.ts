// Two kinds of theme live here, selected from one picker and persisted to localStorage (a pure UI
// preference, no backend round-trip):
//   - 'accent'  — overrides only --primary/--accent as inline styles on <html>, layered over the
//                 app's default palette. Wins over both :root and .dark.
//   - 'palette' — a full token set (background, card, sidebar, radius, …) for light AND dark, defined
//                 as a `.theme-<id>` class in layout.css. Applied by toggling that class on <html>.
//
// On top of whichever preset is selected sits the *custom* layer (accent colour, background tint,
// roundness, fonts). It's inline styles too, applied after the preset, so it wins over both kinds
// and survives switching presets. Anything the user hasn't touched stays null and the preset shows
// through — the customization is a set of overrides, not a rival theme to maintain.

import { convertFileSrc } from '@tauri-apps/api/core';
import { hexToHsv, isLight, nearestHue } from './color';
import { artworkAccent, warmAccent } from './artcolor';
import { allowFontFile, getDesktopEnvironment, linkSyncLook, onLinkSyncTheme } from './api';
import { setMode as baseSetMode, toggleMode as baseToggleMode, userPrefersMode } from 'mode-watcher';

export type ThemeId =
	| 'monochrome'
	| 'catppuccin'
	| 'tokyonight'
	| 'caffeine'
	| 'neon'
	| 'breeze'
	| 'amoled'
	| 'glassy'
	| 'native';

// `color` is just the picker swatch.
type Theme = { id: ThemeId; label: string; color: string };

export const THEMES: Theme[] = [
	{ id: 'monochrome', label: 'Monochrome', color: 'oklch(0.985 0 0)' },
	{ id: 'amoled', label: 'AMOLED', color: 'oklch(0 0 0)' },
	{ id: 'catppuccin', label: 'Catppuccin', color: 'oklch(0.5547 0.2503 297.0156)' },
	{ id: 'tokyonight', label: 'Tokyo Night', color: 'oklch(0.3593 0.0513 273.1802)' },
	{ id: 'glassy', label: 'Glassy', color: 'oklch(0.7 0.15 220)' },
	{ id: 'native', label: 'Native', color: 'oklch(0.58 0.18 250)' },
	{ id: 'caffeine', label: 'Caffeine', color: 'oklch(0.4341 0.0392 41.9938)' },
	{ id: 'neon', label: 'Neon', color: 'oklch(0.6726 0.2904 341.4084)' },
	{ id: 'breeze', label: 'Breeze', color: 'oklch(0.7227 0.1920 149.5793)' }
];

// A removed accent preset falls back to monochrome, carrying its colour over as a custom
// accent so someone who had chosen Blue stays blue.
const LEGACY_ACCENTS: Record<string, string | null> = {
	rose: '#e11d48',
	blue: '#2563eb',
	lime: '#16a34a',
	purple: '#7c3aed',
	teal: '#0d9488'
};

/** Font stacks bundled with the app (imported in layout.css). "System" needs no download. */
export const FONTS: { label: string; value: string }[] = [
	{ label: 'Inter', value: "'Inter Variable', 'Inter', system-ui, sans-serif" },
	{ label: 'Bricolage Grotesque', value: "'Bricolage Grotesque Variable', 'Bricolage Grotesque', sans-serif" },
	{ label: 'Outfit', value: "'Outfit Variable', sans-serif" },
	{ label: 'IBM Plex Sans', value: "'IBM Plex Sans Variable', sans-serif" },
	{ label: 'Oxanium', value: "'Oxanium Variable', sans-serif" },
	{ label: 'Montserrat', value: "'Montserrat Variable', sans-serif" },
	{ label: 'DM Sans', value: "'DM Sans Variable', sans-serif" },
	{ label: 'System', value: 'ui-sans-serif, system-ui, sans-serif' }
];

/** The custom layer. `null` = untouched, so the selected preset decides. */
export type Custom = {
	accent: string | null; // hex
	hue: number | null; // 0–360, tints the default palette's neutrals
	radius: number | null; // px (e.g. 0 to 28px)
	fontSans: string | null; // a CSS font-family value
	fontHeading: string | null;
	fontLyrics: string | null;
	// Font files the user loaded from disk, by absolute path. Not an override — a small library that
	// both font rows can then choose from, which is why `resetCustom` leaves it alone.
	fontFiles: string[];
};

const KEY = 'primary-theme';
const CUSTOM_KEY = 'custom-theme';
const APPEARANCE_KEY = 'appearance';
const PALETTE_CLASSES = THEMES.map((t) => `theme-${t.id}`);
const ACCENT_VARS = [
	'--primary',
	'--primary-foreground',
	'--accent',
	'--accent-foreground',
	'--ring',
	'--sidebar-primary',
	'--sidebar-primary-foreground',
	'--sidebar-accent',
	'--sidebar-accent-foreground',
	'--sidebar-ring',
	'--primary-rgb'
];
/** Set on <html> while the artwork tint is live; the surface rules in layout.css hang off it. */
const TINT_CLASS = 'art-tint';
const CUSTOM_VARS = ['--hue', '--radius', '--font-sans', '--font-heading', '--font-lyrics'];
const ON_DARK = 'oklch(0.985 0 0)';
const ON_LIGHT = 'oklch(0.205 0 0)';
export const onAccent = (color: string) => (isLight(color) ? ON_LIGHT : ON_DARK);

/** Reactive current selection, so the picker reflects it. */
export const theme = $state<{ id: ThemeId }>({ id: 'monochrome' });
export const custom = $state<Custom>({
	accent: null,
	hue: null,
	radius: null,
	fontSans: null,
	fontHeading: null,
	fontLyrics: null,
	fontFiles: []
});

/**
 * Looks the UI reads directly rather than through a CSS token. Same store and same reasoning as
 * the theme above (a pure UI preference, no backend round-trip), which also means a component can
 * read it during its first render instead of flashing the default while a command round-trips.
 */
export type LogoStyle = 'classic' | 'monochrome';

export const appearance = $state({
	/** Crisp SVG app logo style: dark squircle + crescent ('classic') or minimal 'monochrome'. */
	logoStyle: 'classic' as LogoStyle,
	/** Blur the playing track's artwork behind the now-playing view. */
	artworkBackground: true,
	/**
	 * The now-playing view carries queue and lyrics itself, as tabs, and the player bar's two
	 * buttons switch between them while it's open. Off, those buttons only ever open the floating
	 * side panels, which then sit over the now-playing view like they sit over a page (#62).
	 */
	tabbedPlayer: true,
	/** Starting playback opens the now-playing view. Off, it plays and leaves you where you are (#64). */
	openPlayerOnPlay: true,
	/** Take the accent colour from the playing track's cover, crossfading on each change. */
	artworkAccent: false,
	/** Keep the user's chosen accent color automatically applied across theme preset switches. */
	lockAccent: false,
	/** Disable heavy CSS backdrop-blur and transparency for max rendering speed on low-end devices. */
	reduceTransparency: false,
	/** Reduce animations and transitions across the interface for battery saving and low-spec PCs. */
	reduceMotion: false,

	/** Glassy theme background warping intensity (0.0 to 3.0). */
	glassyWarp: 1.5,
	/** Glassy theme background animation speed (0.1 to 3.0). */
	glassySpeed: 0.5,
	/** Glassy theme background opacity/lightness (0.10 to 1.0). */
	glassyLightness: 0.45,
	/** Glassy theme background blur radius in px (0 to 100). */
	glassyBlur: 50,
	/** Glassy theme background saturation (0.0 to 2.0). */
	glassySaturation: 1.0,

	/** Fullscreen player background warping intensity (0.0 to 3.0). */
	fullscreenWarp: 1.6,
	/** Fullscreen player background animation speed (0.1 to 3.0). */
	fullscreenSpeed: 0.6,
	/** Fullscreen player background opacity/lightness (0.10 to 1.0). */
	fullscreenLightness: 0.45,
	/** Fullscreen player background blur radius in px (0 to 100). */
	fullscreenBlur: 64,
	/** Fullscreen player background saturation (0.0 to 2.0). */
	fullscreenSaturation: 1.0,

	/** Dialog content panel opacity (0.30 to 1.0). */
	dialogOpacity: 0.80,
	/** Navigation sidebar rail opacity (0.10 to 1.0). */
	sidebarOpacity: 0.60,
	/** Cards and list items surface opacity (0.20 to 1.0). */
	cardOpacity: 0.80,
	/** Modal dialog backdrop scrim dimming opacity (0.0 to 0.80). */
	overlayDimming: 0.25,

	/** Lyric word bounce intensity multiplier (0.0 to 2.0). */
	lyricsBounce: 1.0,
	/** Lyric word glow intensity multiplier (0.0 to 2.0). */
	lyricsGlow: 1.0,
	/** Lyric word settle/fall speed multiplier (0.5 to 2.5). */
	lyricsBounceSpeed: 1.0
});

export function applyTranslucencyVars(): void {
	if (typeof document === 'undefined') return;
	const root = document.documentElement;
	root.style.setProperty('--dialog-opacity', String(appearance.dialogOpacity));
	root.style.setProperty('--sidebar-opacity', String(appearance.sidebarOpacity));
	root.style.setProperty('--card-opacity', String(appearance.cardOpacity));
	root.style.setProperty('--overlay-dimming', String(appearance.overlayDimming));
}

export function applyPerformanceClasses(): void {
	if (typeof document === 'undefined') return;
	const root = document.documentElement;
	root.classList.toggle('reduce-transparency', appearance.reduceTransparency);
	root.classList.toggle('reduce-motion', appearance.reduceMotion);
	applyTranslucencyVars();
}

export function setAppearance(patch: Partial<typeof appearance>): void {
	Object.assign(appearance, patch);
	localStorage.setItem(APPEARANCE_KEY, JSON.stringify(appearance));
	applyPerformanceClasses();
}

/**
 * What the tokens resolve to *after* the preset and the overrides are applied. The controls read
 * this so their starting position is wherever the current theme actually sits, instead of a
 * hardcoded default that goes stale the moment a preset moves it.
 */
export const effective = $state({
	hue: 0,
	radius: 5,
	accent: '#ffffff',
	fontSans: '',
	fontHeading: '',
	fontLyrics: ''
});

/**
 * oklch/oklab/rgb/anything CSS -> hex. Painted and read back rather than taken from `fillStyle`,
 * which WebKitGTK hands straight back in whatever space it was given: reading the string only ever
 * worked for the hex accents, so every palette theme's picker opened on black. It matters more now
 * that `--primary` is a registered property (layout.css) and therefore computes to `oklab()` even
 * when it was written as a hex. '#000000' if the colour won't parse, same as before.
 */
let scratchToHex: CanvasRenderingContext2D | null | undefined;
function toHex(color: string): string {
	// One scratch canvas, reused. A fresh 2D context per call is a native allocation the JS heap
	// measurement cannot see, and this runs on most track changes (via `applyArtworkAccent`).
	if (scratchToHex === undefined) {
		const c = document.createElement('canvas');
		c.width = c.height = 1;
		scratchToHex = c.getContext('2d', { willReadFrequently: true });
	}
	const ctx = scratchToHex;
	if (!ctx) return '#000000';
	ctx.fillStyle = '#000000'; // stays, if the engine can't parse what comes next
	ctx.fillStyle = color;
	ctx.fillRect(0, 0, 1, 1);
	const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
	return '#' + [r, g, b].map((c) => c.toString(16).padStart(2, '0')).join('');
}

/**
 * Re-read the tokens. Called after every apply, and by the settings modal on open: toggling
 * light/dark doesn't route through here, and a palette's --primary differs between the two.
 */
export function readBack(): void {
	const cs = getComputedStyle(document.documentElement);
	const g = (n: string) => cs.getPropertyValue(n).trim();
	effective.hue = parseFloat(g('--hue')) || 0;
	const rawRadius = g('--radius');
	if (rawRadius.endsWith('rem')) {
		const parsed = parseFloat(rawRadius);
		effective.radius = Number.isNaN(parsed) ? 5 : Math.round(parsed * 16);
	} else {
		const parsed = parseFloat(rawRadius);
		effective.radius = Number.isNaN(parsed) ? 5 : Math.round(parsed);
	}
	effective.accent = toHex(g('--primary'));
	effective.fontSans = g('--font-sans');
	effective.fontHeading = g('--font-heading');
	effective.fontLyrics = g('--font-lyrics');
}

/** Write the accent quartet, sidebar and ring vars on <html>, foreground picked for legibility on it. */
function setAccentVars(color: string): void {
	const fg = onAccent(color);
	const root = document.documentElement;
	root.style.setProperty('--primary', color);
	root.style.setProperty('--primary-foreground', fg);
	root.style.setProperty('--accent', color);
	root.style.setProperty('--accent-foreground', fg);
	root.style.setProperty('--ring', color);
	root.style.setProperty('--sidebar-primary', color);
	root.style.setProperty('--sidebar-primary-foreground', fg);
	root.style.setProperty('--sidebar-accent', `color-mix(in oklab, ${color} 22%, var(--sidebar))`);
	root.style.setProperty('--sidebar-accent-foreground', fg);
	root.style.setProperty('--sidebar-ring', color);

	if (color.startsWith('#') && color.length >= 7) {
		const r = parseInt(color.slice(1, 3), 16);
		const g = parseInt(color.slice(3, 5), 16);
		const b = parseInt(color.slice(5, 7), 16);
		if (!Number.isNaN(r) && !Number.isNaN(g) && !Number.isNaN(b)) {
			root.style.setProperty('--primary-rgb', `${r}, ${g}, ${b}`);
		}
	}
}

let currentDesktopEnv = 'windows';

export function detectDesktopEnvironment(): void {
	if (typeof window === 'undefined') return;
	getDesktopEnvironment()
		.then((de) => {
			currentDesktopEnv = de;
			document.documentElement.setAttribute('data-native-de', de);
			if (theme.id === 'native') apply();
		})
		.catch(() => {
			if (navigator.userAgent.includes('Macintosh') || navigator.userAgent.includes('Mac OS')) {
				currentDesktopEnv = 'macos';
			} else if (navigator.userAgent.includes('Linux')) {
				currentDesktopEnv = 'gnome';
			} else {
				currentDesktopEnv = 'windows';
			}
			document.documentElement.setAttribute('data-native-de', currentDesktopEnv);
			if (theme.id === 'native') apply();
		});
}

function apply(): void {
	const t = THEMES.find((x) => x.id === theme.id) ?? THEMES[0];
	const root = document.documentElement;
	// Reset every mechanism first, so switching palettes (or clearing a
	// custom override) never leaves the previous choice's inline vars or class behind.
	[...ACCENT_VARS, ...CUSTOM_VARS, '--art-h'].forEach((v) => root.style.removeProperty(v));
	root.classList.remove(...PALETTE_CLASSES, TINT_CLASS);
	root.classList.add(`theme-${t.id}`);

	if (t.id === 'native') {
		root.setAttribute('data-native-de', currentDesktopEnv);
		if (custom.radius === null) {
			const deRadius =
				currentDesktopEnv === 'kde'
					? '0.3rem'
					: currentDesktopEnv === 'gnome'
					? '0.75rem'
					: currentDesktopEnv === 'macos'
					? '0.65rem'
					: '0.5rem';
			root.style.setProperty('--radius', deRadius);
		}
		if (!custom.fontSans) {
			const deFont =
				currentDesktopEnv === 'kde'
					? "'Noto Sans', system-ui, sans-serif"
					: currentDesktopEnv === 'gnome'
					? "'Cantarell', 'Inter', system-ui, sans-serif"
					: currentDesktopEnv === 'macos'
					? "-apple-system, BlinkMacSystemFont, 'SF Pro Text', system-ui, sans-serif"
					: "'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif";
			root.style.setProperty('--font-sans', deFont);
			root.style.setProperty('--font-heading', deFont);
		}
	}

	if (custom.accent) setAccentVars(custom.accent);
	// Last, so the artwork wins while it's on and the user's own theme is back the moment it isn't.
	if (art) setArtVars(art);
	if (custom.hue !== null) root.style.setProperty('--hue', String(custom.hue));
	if (custom.radius !== null) {
		const r = Array.isArray(custom.radius) ? (custom.radius as unknown as number[])[0] : custom.radius;
		const n = typeof r === 'number' ? r : parseFloat(String(r));
		root.style.setProperty('--radius', `${Number.isNaN(n) ? 5 : n}px`);
	}
	if (custom.fontSans) root.style.setProperty('--font-sans', custom.fontSans);
	if (custom.fontHeading) root.style.setProperty('--font-heading', custom.fontHeading);
	if (custom.fontLyrics) root.style.setProperty('--font-lyrics', custom.fontLyrics);

	readBack();
}

const PREVIOUS_KEY = 'previous-theme';
let previousTheme: ThemeId = 'monochrome';

export function applyTheme(id: ThemeId): void {
	const validId = THEMES.some((t) => t.id === id) ? id : THEMES[0].id;
	if (theme.id !== 'glassy' && validId === 'glassy') {
		previousTheme = theme.id;
		localStorage.setItem(PREVIOUS_KEY, previousTheme);
	} else if (validId !== 'glassy') {
		previousTheme = validId;
		localStorage.setItem(PREVIOUS_KEY, previousTheme);
	}
	theme.id = validId;
	if (!appearance.lockAccent) {
		custom.accent = null;
	}
	persist();
	apply();
	localStorage.setItem(KEY, theme.id);
	pushLook(true);
}

export function toggleGlassyTheme(enabled: boolean): void {
	if (enabled) {
		applyTheme('glassy');
	} else {
		const fallback = previousTheme && previousTheme !== 'glassy' ? previousTheme : 'monochrome';
		applyTheme(fallback);
	}
}

const persist = () => localStorage.setItem(CUSTOM_KEY, JSON.stringify(custom));

export function setCustom(patch: Partial<Custom>): void {
	if (patch.radius !== undefined && patch.radius !== null) {
		const r = Array.isArray(patch.radius) ? (patch.radius as unknown as number[])[0] : patch.radius;
		const n = typeof r === 'number' ? r : parseFloat(String(r));
		patch.radius = Number.isNaN(n) ? null : n;
	}
	Object.assign(custom, patch);
	apply();
	persist();
	pushLook(true);
}

/** Drops the overrides. Loaded font *files* stay: they're assets, not a setting. */
export function resetCustom(): void {
	setCustom({ accent: null, hue: null, radius: null, fontSans: null, fontHeading: null, fontLyrics: null });
}

/** True when nothing is overridden, so the UI can disable the reset. */
export function isDefaultCustom(): boolean {
	return !custom.accent && custom.hue === null && custom.radius === null && !custom.fontSans && !custom.fontHeading && !custom.fontLyrics;
}

// --- Font files loaded from disk -------------------------------------------------------------
// Each file becomes an @font-face keyed on its filename, so it shows up in both font dropdowns
// like a bundled family. Only the path is stored: re-reading the file each launch keeps a 4 MB
// variable font out of localStorage, at the cost of the entry going dead if the file moves.

const FONT_STYLE_ID = 'custom-font-files';

/** Family name for a loaded file: its base name, minus extension and anything CSS-unsafe. */
export function fileFamily(path: string): string {
	const base = path.split(/[\\/]/).pop() ?? path;
	// ponytail: two files with the same name collide on one family — last one registered wins.
	return base.replace(/\.[^.]+$/, '').replace(/[^\w \-]/g, '').trim() || 'Custom font';
}

/** Loaded files as font-dropdown entries, so they sit alongside the bundled ones. */
export function fileFonts(): { label: string; value: string }[] {
	return custom.fontFiles.map((p) => ({
		label: fileFamily(p),
		value: `'${fileFamily(p)}', sans-serif`
	}));
}

/** Drop a path from the library, and clear any font row still pointing at its family. */
function forget(path: string): void {
	custom.fontFiles = custom.fontFiles.filter((p) => p !== path);
	const gone = `'${fileFamily(path)}', sans-serif`;
	if (custom.fontSans === gone) custom.fontSans = null;
	if (custom.fontHeading === gone) custom.fontHeading = null;
	if (custom.fontLyrics === gone) custom.fontLyrics = null;
}

/**
 * (Re)build the `@font-face` rules, and forget any file that has since been deleted or moved —
 * the grant is what tells us, since it checks the file exists. Without the pruning, a font that is
 * no longer on disk keeps its dropdown entry and its row keeps *claiming* to use it while the app
 * silently renders the fallback. Runs at startup and whenever the settings modal opens.
 */
export async function registerFontFiles(): Promise<void> {
	const rules: string[] = [];
	const missing: string[] = [];
	for (const path of custom.fontFiles) {
		try {
			// Grant the URL before the rule exists: a font that 403s once is never retried.
			await allowFontFile(path);
		} catch {
			missing.push(path);
			continue;
		}
		const safeSrc = convertFileSrc(path).replace(/['()\\]/g, (c) => `\\${c}`);
		rules.push(
			`@font-face { font-family: '${fileFamily(path)}'; src: url('${safeSrc}'); }`
		);
	}
	if (missing.length) {
		missing.forEach(forget);
		persist();
		apply(); // a row that pointed at a missing font falls back to the preset's, visibly
	}
	let el = document.getElementById(FONT_STYLE_ID);
	if (!el) {
		el = document.createElement('style');
		el.id = FONT_STYLE_ID;
		document.head.append(el);
	}
	el.textContent = rules.join('\n');
}

/** Load a font file the user picked. Throws (for the caller to report) if it can't be granted. */
export async function addFontFile(path: string): Promise<string> {
	await allowFontFile(path);
	if (!custom.fontFiles.includes(path)) custom.fontFiles.push(path);
	persist();
	await registerFontFiles();
	return fileFamily(path);
}

export function removeFontFile(path: string): void {
	forget(path);
	persist();
	apply();
	registerFontFiles();
}

/** First family in a font stack, unquoted — what the UI shows and matches on. */
export function familyName(stack: string): string {
	return (stack.split(',')[0] ?? '').replace(/["']/g, '').trim();
}

/**
 * Is this font family installed? Renders a string in it and compares the width against a fallback.
 * ponytail: a custom font that happens to measure exactly like monospace reads as missing. It's a
 * hint next to the input, not a gate — the font is applied either way.
 */
export function fontAvailable(name: string): boolean {
	const ctx = document.createElement('canvas').getContext('2d');
	if (!ctx || !name.trim()) return true;
	const probe = 'mmmmmmmmmmlli';
	ctx.font = '72px monospace';
	const base = ctx.measureText(probe).width;
	ctx.font = `72px "${name}", monospace`;
	return ctx.measureText(probe).width !== base;
}

// --- Artwork colours --------------------------------------------------------------------------
// The playing cover's colour, layered on top of the preset and the custom accent, so switching it
// off puts the user's own theme straight back. Not persisted: it's derived from whatever is
// playing, and the next track overwrites it.
//
// Two things come out of one colour: the accent quartet (inline vars, as everywhere else) and
// --art-h, the hue every surface in the `.art-tint` rules is derived from (layout.css).
//
// The crossfade between tracks is CSS, not JS: `--art-h`, `--primary` and `--accent` are registered
// with @property in layout.css, so setting them once starts an interpolation the engine owns. This
// used to be a requestAnimationFrame loop, which meant ~36 style invalidations of the whole
// document, driven from the main thread, landing exactly on the frames the track change was
// already paying for. All that is left here is picking the target and keeping the hue continuous.

let art: { h: number; hex: string } | null = null;
let wanted = '';

/** Push the current artwork colour into the accent vars and the tint hue. */
function setArtVars(c: { h: number; hex: string }): void {
	setAccentVars(c.hex);
	document.documentElement.style.setProperty('--art-h', c.h.toFixed(1));
	document.documentElement.classList.add(TINT_CLASS);
}

/**
 * Point the theme at a cover URL. `null`/undefined (setting off, nothing playing) drops the layer
 * immediately; an unreadable or colourless image leaves the current colours alone rather than
 * flashing to grey.
 */
export function applyArtworkAccent(url: string | undefined | null): void {
	wanted = url ?? '';
	if (!url) {
		if (art) {
			art = null;
			apply();
		}
		return;
	}
	artworkAccent(url).then((hex) => {
		if (wanted !== url) return; // a faster track change already won
		if (!hex) {
			if (art) {
				art = null;
				apply();
			}
			return;
		}
		if (art?.hex === hex) return; // same colour (a repeat, or the queue moved under us)
		const hsv = hexToHsv(hex);
		if (!hsv) return;
		// Continuous, never rewrapped: the CSS transition on --art-h is a plain number lerp, so the
		// short way round the wheel has to be baked into the value it lands on. The first track has
		// no previous target, so it starts from whatever --art-h currently resolves to.
		const from =
			art?.h ??
			(parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--art-h')) || 0);
		art = { h: nearestHue(from, hsv.h), hex };
		apply(); // through the normal path, so `effective` and the pickers agree
	});
}

/** Decode a cover the user is about to hear, so its colour is ready the instant the track flips. */
export function prewarmArtworkAccent(url: string | undefined | null): void {
	if (url) warmAccent(url);
}

/** Apply the stored theme + customization on startup (defaults to monochrome, no overrides). */
export function initTheme(): void {
	const stored = localStorage.getItem(KEY);
	if (stored && stored in LEGACY_ACCENTS) {
		const hex = LEGACY_ACCENTS[stored];
		if (hex && !custom.accent) {
			custom.accent = hex;
			persist();
		}
		theme.id = 'monochrome';
		localStorage.setItem(KEY, theme.id);
	} else {
		theme.id = stored && THEMES.some((t) => t.id === stored) ? (stored as ThemeId) : 'monochrome';
	}
	const storedPrev = localStorage.getItem(PREVIOUS_KEY) as ThemeId | null;
	if (storedPrev && storedPrev !== 'glassy' && THEMES.some((t) => t.id === storedPrev)) {
		previousTheme = storedPrev;
	} else if (theme.id !== 'glassy') {
		previousTheme = theme.id;
	}
	try {
		const saved = JSON.parse(localStorage.getItem(CUSTOM_KEY) ?? '{}');
		// Only keys we know about, only the shape we expect: a hand-edited or older localStorage
		// entry must not be able to write arbitrary properties into the inline style.
		for (const k of ['accent', 'fontSans', 'fontHeading', 'fontLyrics'] as const) {
			if (typeof saved?.[k] === 'string') custom[k] = saved[k];
		}
		if (typeof saved?.radius === 'number') {
			custom.radius = saved.radius <= 2.0 ? Math.round(saved.radius * 16) : Math.round(saved.radius);
		} else if (Array.isArray(saved?.radius) && typeof saved.radius[0] === 'number') {
			const r = saved.radius[0];
			custom.radius = r <= 2.0 ? Math.round(r * 16) : Math.round(r);
		}
		for (const k of ['hue'] as const) {
			if (typeof saved?.[k] === 'number') custom[k] = saved[k];
		}
		if (Array.isArray(saved?.fontFiles)) {
			custom.fontFiles = saved.fontFiles.filter((p: unknown) => typeof p === 'string');
		}
	} catch {
		// unparseable — start clean
	}
	try {
		const saved = JSON.parse(localStorage.getItem(APPEARANCE_KEY) ?? '{}');
		for (const k of ['artworkBackground', 'tabbedPlayer', 'openPlayerOnPlay', 'artworkAccent', 'lockAccent', 'reduceTransparency', 'reduceMotion'] as const) {
			if (typeof saved?.[k] === 'boolean') appearance[k] = saved[k];
		}
		for (const k of [
			'glassyWarp',
			'glassyLightness',
			'glassyBlur',
			'glassySaturation',
			'fullscreenWarp',
			'fullscreenLightness',
			'fullscreenBlur',
			'fullscreenSaturation',
			'dialogOpacity',
			'sidebarOpacity',
			'cardOpacity',
			'overlayDimming',
			'lyricsBounce',
			'lyricsGlow',
			'lyricsBounceSpeed'
		] as const) {
			if (typeof saved?.[k] === 'number') appearance[k] = saved[k];
		}
	} catch {
		// unparseable — keep the defaults
	}
	apply();
	applyPerformanceClasses();
	detectDesktopEnvironment();
	// Async (each file needs its URL granted first), so the app paints in the fallback font for a
	// frame or two before a loaded font swaps in.
	if (custom.fontFiles.length) registerFontFiles();
}

/**
 * Smooth transition between light and dark mode.
 * Uses the View Transitions API for an ultra-smooth circular reveal animation when available,
 * and falls back to a CSS class-based crossfade.
 */
export function smoothToggleMode(event?: MouseEvent): void {
	if (typeof document === 'undefined') {
		baseToggleMode();
		return;
	}

	const doc = document as unknown as {
		startViewTransition?: (updateCallback: () => Promise<void> | void) => {
			ready: Promise<void>;
			finished: Promise<void>;
		};
	};

	const prefersReducedMotion =
		typeof window !== 'undefined' &&
		window.matchMedia('(prefers-reduced-motion: reduce)').matches;

	if (typeof doc.startViewTransition !== 'function' || prefersReducedMotion || appearance.reduceMotion) {
		const root = document.documentElement;
		root.classList.add('theme-transition');
		baseToggleMode();
		setTimeout(() => {
			root.classList.remove('theme-transition');
		}, 450);
		return;
	}

	const x = event?.clientX ?? (typeof window !== 'undefined' ? window.innerWidth / 2 : 0);
	const y = event?.clientY ?? (typeof window !== 'undefined' ? window.innerHeight / 2 : 0);
	const endRadius = Math.hypot(
		Math.max(x, (typeof window !== 'undefined' ? window.innerWidth : 800) - x),
		Math.max(y, (typeof window !== 'undefined' ? window.innerHeight : 600) - y)
	);

	const root = document.documentElement;
	root.classList.add('theme-transition');

	const transition = doc.startViewTransition(() => {
		baseToggleMode();
	});

	transition.ready.then(() => {
		const clipPath = [
			`circle(0px at ${x}px ${y}px)`,
			`circle(${endRadius}px at ${x}px ${y}px)`
		];
		root.animate(
			{
				clipPath
			},
			{
				duration: 400,
				easing: 'cubic-bezier(0.16, 1, 0.3, 1)',
				pseudoElement: '::view-transition-new(root)'
			}
		);
	});

	transition.finished.finally(() => {
		root.classList.remove('theme-transition');
		pushLook(true);
	});
}

// --- Device Link theme sync (`devicelink_sync.rs`) ------------------------------------------

export interface LinkedLook {
	theme?: string;
	mode?: 'light' | 'dark' | 'system';
	accent?: string | null;
	hue?: number | null;
	radius_px?: number | null;
}

function currentLook(): LinkedLook {
	return {
		theme: theme.id,
		mode: (userPrefersMode.current as 'light' | 'dark' | 'system' | undefined) ?? 'system',
		accent: custom.accent,
		hue: custom.hue,
		radius_px: custom.radius
	};
}

let lookPushTimer: ReturnType<typeof setTimeout> | undefined;

export function pushLook(user = false): void {
	if (typeof window === 'undefined') return;
	clearTimeout(lookPushTimer);
	const send = () => {
		linkSyncLook(currentLook(), user).catch(() => {});
	};
	if (user) lookPushTimer = setTimeout(send, 350);
	else send();
}

export function applyLinkedLook(raw: unknown): void {
	if (!raw || typeof raw !== 'object') return;
	const look = raw as LinkedLook;
	if (typeof look.theme === 'string' && THEMES.some((t) => t.id === look.theme)) {
		theme.id = look.theme as ThemeId;
		localStorage.setItem(KEY, theme.id);
	}
	if (look.mode === 'light' || look.mode === 'dark' || look.mode === 'system') {
		baseSetMode(look.mode);
	}
	if (look.accent !== undefined) {
		custom.accent = typeof look.accent === 'string' && look.accent.trim() ? look.accent : null;
	}
	if (look.hue !== undefined) {
		custom.hue = typeof look.hue === 'number' && Number.isFinite(look.hue) ? look.hue : null;
	}
	if (look.radius_px !== undefined) {
		custom.radius = typeof look.radius_px === 'number' && Number.isFinite(look.radius_px) ? look.radius_px : null;
	}
	persist();
	apply();
	pushLook(false);
}

export function watchLinkedTheme(): () => void {
	pushLook(false);
	const sub = onLinkSyncTheme((payload) => applyLinkedLook(payload));
	return () => void sub.then((u) => u());
}
