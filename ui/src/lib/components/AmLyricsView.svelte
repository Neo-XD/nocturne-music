<script lang="ts">
	import { browser } from '$app/environment';
	import * as api from '$lib/api';
	import { LyricClock } from '$lib/lyric-clock';
	import { lyricsSync, playback } from '$lib/player.svelte';
	import { appearance } from '$lib/theme.svelte';

	interface AmLyricsElement extends HTMLElement {
		currentTime: number;
		ttml?: string;
		interpolate: boolean;
		autoScroll: boolean;
		noAutoAlternates: boolean;
		lineMotion: 'staggered' | 'uniform' | 'instant';
		highlightColor: string;
		fontFamily?: string;
		updateComplete?: Promise<unknown>;
	}

	let {
		ttml,
		expanded = false,
		compact = false,
		showRomanized = true
	}: {
		ttml: string;
		expanded?: boolean;
		compact?: boolean;
		showRomanized?: boolean;
	} = $props();

	let host: HTMLDivElement | undefined = $state();
	let amElement = $state.raw<AmLyricsElement | null>(null);

	// Hide am-lyrics' built-in header toolbar and keep footer in layout so scroll range stays intact.
	const HIDE_CHROME =
		'.lyrics-header { display: none !important; }' +
		'.lyrics-footer { visibility: hidden !important; pointer-events: none !important; }';

	const FAR_LINES =
		'.lyrics-line:not(.active):not(.pre-active):not(.lyrics-activest):not(.post-active-line):not(.next-active-line)' +
		':not(.prev-2):not(.prev-3):not(.next-2):not(.next-3):not(.lyrics-gap) { opacity: 0.46; }';

	const SIZING =
		':host([data-full]) .lyrics-container { --lyplus-font-size-base: clamp(24px, 2.4vw, 40px); --lyplus-font-size-subtext: 0.52em; --am-lyrics-line-height: 1.22; --am-lyrics-line-spacing: 0.7em; --lyrics-scroll-padding-top: 39%; --am-lyrics-inline-padding: 28px; padding-top: var(--am-lyric-pad, 38%) !important; padding-bottom: var(--am-lyric-pad, 38%) !important; }' +
		':host([data-compact]) .lyrics-container { --lyplus-font-size-base: 14px; --lyplus-font-size-subtext: 0.68em; --am-lyrics-line-height: 1.3; --am-lyrics-line-spacing: 0.55em; --lyrics-scroll-padding-top: 38%; --am-lyrics-inline-padding: 8px; padding-top: var(--am-lyric-pad, 36%) !important; padding-bottom: var(--am-lyric-pad, 36%) !important; scrollbar-width: none; }' +
		':host([data-compact]) .lyrics-container::-webkit-scrollbar { display: none; }' +
		':host(:not([data-full]):not([data-compact])) .lyrics-container { --lyplus-font-size-base: clamp(16px, var(--am-lyric-font, 21px), 22px); --lyplus-font-size-subtext: 0.54em; --am-lyrics-line-height: 1.25; --am-lyrics-line-spacing: 0.62em; --lyrics-scroll-padding-top: 39%; --am-lyrics-inline-padding: 16px; padding-top: var(--am-lyric-pad, 38%) !important; padding-bottom: var(--am-lyric-pad, 38%) !important; }' +
		'.lyrics-romanization-container { font-size: var(--lyplus-font-size-subtext, 0.52em) !important; font-weight: 500; opacity: 0.75; padding-top: 0.16em !important; }' +
		'.romanized-line { font-size: var(--lyplus-font-size-subtext, 0.52em) !important; opacity: 0.72; }' +
		'.lyrics-line.active .lyrics-syllable.highlight, .lyrics-line.active { filter: var(--am-lyric-glow-filter, none); }';

	$effect(() => {
		const el = host;
		if (!el) return;
		const glow = Math.max(0, appearance.lyricsGlow);
		if (glow <= 0) {
			el.style.setProperty('--am-lyric-glow-filter', 'none');
		} else {
			const r1 = (10 * glow).toFixed(1);
			const a1 = Math.min(1, 0.28 * glow).toFixed(2);
			const filter =
				glow > 1.0
					? `drop-shadow(0 0 ${r1}px rgba(255,255,255,${a1})) drop-shadow(0 0 ${(18 * glow).toFixed(1)}px rgba(255,255,255,${Math.min(0.8, 0.2 * (glow - 1)).toFixed(2)}))`
					: `drop-shadow(0 0 ${r1}px rgba(255,255,255,${a1}))`;
			el.style.setProperty('--am-lyric-glow-filter', filter);
		}
		el.style.setProperty('--am-lyric-bounce', String(Math.max(0, appearance.lyricsBounce)));
	});

	let containerHeight = $state(0);
	const lyricPadPx = $derived(Math.max(20, Math.round(containerHeight * 0.38)));
	const sidebarFontPx = $derived(Math.max(15, Math.min(21, Math.round(containerHeight * 0.055))));

	$effect(() => {
		const el = host;
		if (!el || typeof ResizeObserver === 'undefined') return;
		const update = () => {
			const h = el.clientHeight;
			if (h > 0 && Math.abs(h - containerHeight) >= 2) {
				containerHeight = h;
			}
		};
		update();
		const ro = new ResizeObserver(update);
		ro.observe(el);
		return () => ro.disconnect();
	});

	// Timestamped player reading shared with the RAF loop without triggering Svelte reactivity per frame.
	let latestPosMs = 0;
	let latestSampledAt = Number.NaN;
	let lastRawPosSecs = 0;
	let lastOffsetMs = 0;
	let discontinuity = 0;

	$effect(() => {
		const posSecs = playback.position;
		const offsetMs = lyricsSync.currentOffsetMs;
		const now = performance.now();
		if (
			offsetMs !== lastOffsetMs ||
			posSecs < lastRawPosSecs - 0.35 ||
			posSecs > lastRawPosSecs + 1.5
		) {
			discontinuity++;
		}
		lastRawPosSecs = posSecs;
		lastOffsetMs = offsetMs;
		latestPosMs = Math.max(0, posSecs * 1000 + offsetMs);
		latestSampledAt = now;
		if (playback.paused && amElement) {
			amElement.currentTime = latestPosMs;
		}
	});

	$effect(() => {
		if (!browser || !host) return;
		const container = host;
		let cancelled = false;
		let el: AmLyricsElement | null = null;
		const unmounted = new AbortController();

		const onLineClick = (event: Event) => {
			const timestamp = (event as CustomEvent<{ timestamp: number }>).detail?.timestamp;
			if (typeof timestamp !== 'number') return;
			const targetSecs = Math.max(0, (timestamp - lyricsSync.currentOffsetMs) / 1000);
			discontinuity++;
			playback.position = targetSecs;
			api.seek(targetSecs);
		};

		void import('@uimaxbai/am-lyrics/am-lyrics.js').then(() => {
			if (cancelled) return;
			el = document.createElement('am-lyrics') as AmLyricsElement;
			el.ttml = ttml;
			el.interpolate = true;
			el.autoScroll = true;
			el.noAutoAlternates = true;
			(el as unknown as { showRomanization: boolean }).showRomanization = showRomanized;
			el.lineMotion = 'staggered';
			el.highlightColor = '#ffffff';
			el.fontFamily =
				"var(--font-lyrics, var(--font-heading, 'DM Sans', system-ui, sans-serif))";
			el.className = 'block h-full w-full min-h-0 flex-1 overflow-hidden';
			el.toggleAttribute('data-full', expanded);
			el.toggleAttribute('data-compact', compact);
			el.currentTime = latestPosMs;
			el.addEventListener('line-click', onLineClick);
			container.append(el);
			amElement = el;

			void Promise.resolve(el.updateComplete).then(() => {
				if (cancelled || !el?.shadowRoot) return;
				const sheet = new CSSStyleSheet();
				sheet.replaceSync(HIDE_CHROME + FAR_LINES + SIZING);
				el.shadowRoot.adoptedStyleSheets = [...el.shadowRoot.adoptedStyleSheets, sheet];

				const scroller = el.shadowRoot.querySelector('.lyrics-container');
				if (scroller) {
					const updateFade = () =>
						container.style.setProperty(
							'--lyrics-top-fade',
							`${Math.min(scroller.scrollTop, 72)}px`
						);
					updateFade();
					scroller.addEventListener('scroll', updateFade, {
						passive: true,
						signal: unmounted.signal
					});
				}
			});
		});

		return () => {
			cancelled = true;
			unmounted.abort();
			if (el) {
				el.removeEventListener('line-click', onLineClick);
				el.remove();
			}
			amElement = null;
		};
	});

	$effect(() => {
		if (!amElement) return;
		amElement.toggleAttribute('data-full', expanded);
		amElement.toggleAttribute('data-compact', compact);
		(amElement as unknown as { showRomanization: boolean }).showRomanization = showRomanized;
	});

	$effect(() => {
		if (amElement && amElement.ttml !== ttml) {
			discontinuity++;
			amElement.ttml = ttml;
		}
	});

	$effect(() => {
		const el = amElement;
		const paused = playback.paused;
		const trackId = playback.now?.videoId;
		if (!el) return;

		void trackId;
		const clock = new LyricClock(latestPosMs);
		if (paused) {
			clock.hold(latestPosMs, performance.now());
			el.currentTime = latestPosMs;
			return;
		}

		let frameId = 0;
		const shouldPauseHidden = () => document.hidden;
		const tick = () => {
			if (shouldPauseHidden()) {
				frameId = 0;
				return;
			}
			const now = performance.now();
			el.currentTime = clock.frame(now, latestPosMs, latestSampledAt, discontinuity);
			frameId = requestAnimationFrame(tick);
		};
		const onVis = () => {
			if (!shouldPauseHidden() && !frameId) {
				frameId = requestAnimationFrame(tick);
			}
		};
		document.addEventListener('visibilitychange', onVis);
		if (!shouldPauseHidden()) {
			frameId = requestAnimationFrame(tick);
		}
		return () => {
			document.removeEventListener('visibilitychange', onVis);
			if (frameId) cancelAnimationFrame(frameId);
		};
	});
</script>

<div
	bind:this={host}
	class="flex min-h-0 flex-1 overflow-hidden"
	style="--am-lyric-pad: {lyricPadPx}px; --am-lyric-font: {sidebarFontPx}px; mask-image: linear-gradient(180deg, transparent, #000 var(--lyrics-top-fade, 0px), #000 88%, transparent); -webkit-mask-image: linear-gradient(180deg, transparent, #000 var(--lyrics-top-fade, 0px), #000 88%, transparent);"
></div>
