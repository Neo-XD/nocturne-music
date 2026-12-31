<script module lang="ts">
	import { prefs as playerPrefs } from '$lib/player.svelte';

	const lyricsPrefs = {
		get romanized() {
			return playerPrefs.showRomanizedLyrics;
		},
		set romanized(v: boolean) {
			playerPrefs.showRomanizedLyrics = v;
			if (typeof localStorage !== 'undefined') {
				localStorage.setItem('show_romanized_lyrics', String(v));
			}
		},
		translated: true
	};

	export { lyricsPrefs as prefs };

	export function toggle(pref: 'romanized' | 'translated') {
		if (pref === 'romanized') {
			lyricsPrefs.romanized = !lyricsPrefs.romanized;
		} else {
			lyricsPrefs.translated = !lyricsPrefs.translated;
		}
	}
</script>

<script lang="ts">
	import * as api from '$lib/api';
	import { link } from '$lib/link.svelte';
	import { appearance } from '$lib/theme.svelte';
	import KaraokeButton from './KaraokeButton.svelte';
	import {
		playback,
		lyricsSync,
		prefs,
		type LyricsAnimationStyle
	} from '$lib/player.svelte';
	import LyricsSourcePopover from '$lib/components/LyricsSourcePopover.svelte';
	import AmLyricsView from '$lib/components/AmLyricsView.svelte';
	import { lyricsToTtml } from '$lib/lyrics-ttml';

	// `expanded` only sizes the type and centres the column. The owner of the extra room (the side
	// panel, or the now-playing view) decides how much there is. Toggling it must not remount this
	// component, or the lyrics refetch and the scroll position is lost.
	// `compact` is the mini-player: a ~220px column with no room for the source footer or a
	// scrollbar. It only shrinks the type and chrome; the sync/auto-scroll logic is identical.
	let {
		expanded = false,
		compact = false,
		preview = null
	}: {
		expanded?: boolean;
		compact?: boolean;
		preview?: api.Lyrics | null;
	} = $props();

	/** "3:21" / "1:02:03" → seconds. */
	function durationSecs(d?: string): number | undefined {
		if (!d) return undefined;
		const parts = d.split(':').map(Number);
		if (!parts.length || parts.some(Number.isNaN)) return undefined;
		return parts.reduce((a, b) => a * 60 + b, 0);
	}

	let lyrics = $state<api.Lyrics | null>(null);
	let loading = $state(true);
	let scroller: HTMLElement | undefined = $state();
	let pickerOpen = $state(false);

	$effect(() => {
		const unlisten = api.onLyricsUpdated((payload) => {
			if (payload.video_id !== playback.now?.videoId) return;
			lyrics = payload.lyrics;
		});
		return () => {
			unlisten.then((u) => u());
		};
	});

	const currentAlbum = $derived.by(() => {
		const now = playback.now;
		if (!now) return undefined;
		const queueItem = playback.queue.items[playback.queue.currentIndex];
		return queueItem?.video_id === now.videoId ? queueItem.album : undefined;
	});

	// videoId of the fetch whose result is (or will be) shown — guards stale responses.
	let requested = '';
	let currentTrackId = '';

	$effect(() => {
		const vid = playback.now?.videoId;
		if (vid && vid !== currentTrackId) {
			currentTrackId = vid;
			hasScrolled = false;
			userScrollUntil = 0;
			if (scroller) {
				scroller.scrollTo({ top: 0, behavior: 'instant' });
			}
		}
	});

	$effect(() => {
		if (preview) {
			lyrics = preview;
			loading = false;
			return;
		}
		const now = playback.now;
		if (!now) {
			requested = '';
			lyrics = null;
			loading = false;
			return;
		}
		if (now.videoId === requested) return;
		const id = (requested = now.videoId);
		loading = true;
		lyrics = null;
		hasScrolled = false;
		userScrollUntil = 0;
		if (scroller) {
			scroller.scrollTo({ top: 0, behavior: 'instant' });
		}
		// Album isn't in now-playing, but the queue item usually has it — better LRCLIB matching.
		const album = playback.queue.items[playback.queue.currentIndex]?.album;
		api.getLyrics({
			videoId: id,
			title: now.title,
			artists: now.artists,
			album: album ?? undefined,
			duration: durationSecs(now.duration)
		})
			.then((l) => {
				if (requested !== id) return;
				lyrics = l;
				loading = false;
				hasScrolled = false;
				userScrollUntil = 0;
				if (scroller) {
					scroller.scrollTo({ top: 0, behavior: 'instant' });
				}
			})
			.catch(() => {
				if (requested !== id) return;
				loading = false;
			});
	});

	// mpv's position arrives ~4x a second. Run a local clock forward from each one so the karaoke
	// sweep moves every frame instead of stepping four times a second.
	let interpolatedPosSecs = $state(playback.position);
	const currentAnimStyle = $derived(prefs.lyricsAnimationStyle || 'am_lyrics');

	const hasRomanized = $derived(!!lyrics?.lines.some((l) => !!l.romanized));

	function toggleRomanized() {
		prefs.showRomanizedLyrics = !prefs.showRomanizedLyrics;
		if (typeof localStorage !== 'undefined') {
			localStorage.setItem('show_romanized_lyrics', String(prefs.showRomanizedLyrics));
		}
	}

	const amLyricsTtml = $derived(
		currentAnimStyle === 'am_lyrics' && lyrics && lyrics.lines.length > 0
			? lyricsToTtml(lyrics, prefs.showRomanizedLyrics)
			: null
	);

	const needsFrameClock = $derived(
		currentAnimStyle !== 'am_lyrics' &&
		!!lyrics?.synced &&
		(currentAnimStyle === 'spicy' ||
			lyrics.lines.some((l) => (l.words?.length ?? 0) > 0 || (prefs.showRomanizedLyrics && (l.romanized_words?.length ?? 0) > 0)))
	);

	$effect(() => {
		const pos = playback.position;
		if (playback.paused || !needsFrameClock) {
			interpolatedPosSecs = pos;
			return;
		}
		const base = pos;
		const baseAt = performance.now();
		interpolatedPosSecs = pos;
		let frameId = 0;
		const shouldPauseHidden = () => document.hidden;
		const tick = () => {
			if (shouldPauseHidden()) {
				frameId = 0;
				return;
			}
			interpolatedPosSecs = base + (performance.now() - baseAt) / 1000;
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

	// Offset adjusted position in ms (BetterLyrics style offset sync)
	const posMs = $derived(interpolatedPosSecs * 1000 + lyricsSync.currentOffsetMs);

	// Duet alignment: singer 1 left, singer 2 right, both/group (v1000/both/all) centered.
	const lineAligns = $derived.by((): ('left' | 'right' | 'center')[] => {
		const lines = lyrics?.lines;
		if (!lines?.length) return [];
		const isBoth = (a: string) => a === 'v1000' || a === 'both' || a === 'all' || a === 'group' || a === 'duet';
		const soloSingers: string[] = [];
		for (const l of lines) {
			const a = l.agent?.trim().toLowerCase();
			if (!a || isBoth(a)) continue;
			if (!soloSingers.includes(a)) soloSingers.push(a);
		}
		if (soloSingers.length < 2) return lines.map(() => 'left');
		// Sort v1, v2, ... numerically so v1 is always left and v2 is always right.
		soloSingers.sort((a, b) => {
			const na = /^v(\d+)$/.exec(a);
			const nb = /^v(\d+)$/.exec(b);
			if (na && nb) return Number(na[1]) - Number(nb[1]);
			return 0;
		});
		return lines.map((l) => {
			const a = l.agent?.trim().toLowerCase();
			if (!a) return 'left';
			if (isBoth(a)) return 'center';
			const idx = soloSingers.indexOf(a);
			return idx >= 0 && idx % 2 === 1 ? 'right' : 'left';
		});
	});

	// Compute start and end times for every line for timing-accurate state and simultaneous lyrics
	const lineTimings = $derived.by(() => {
		const lines = lyrics?.lines;
		if (!lines) return [];
		return lines.map((line, j) => {
			const startMs = line.time_ms ?? 0;
			let endMs = line.end_time_ms;
			if (!endMs || endMs <= startMs) {
				if (line.words && line.words.length > 0) {
					const lastWord = line.words[line.words.length - 1];
					if (lastWord.end_ms && lastWord.end_ms > startMs) {
						endMs = lastWord.end_ms;
					}
				}
			}
			if (!endMs || endMs <= startMs) {
				const next = lines[j + 1];
				if (next?.time_ms !== undefined && next.time_ms > startMs) {
					endMs = next.time_ms;
				} else {
					endMs = startMs + 4000;
				}
			}
			return { startMs, endMs };
		});
	});

	const lingerMs = $derived(currentAnimStyle === 'spicy' ? 140 : 0);

	// Active singing lines (supports simultaneous lyrics!)
	const activeIndices = $derived.by(() => {
		if (!lyrics?.synced || !lineTimings.length) return [];
		const currentMs = posMs;
		const result: number[] = [];

		for (let j = 0; j < lineTimings.length; j++) {
			const { startMs, endMs } = lineTimings[j];
			if (currentMs >= startMs && currentMs < endMs) {
				result.push(j);
			}
		}

		// If pos is in between lines, find last line that started
		if (result.length === 0) {
			let last = -1;
			for (let j = 0; j < lineTimings.length; j++) {
				if (lineTimings[j].startMs <= currentMs) {
					last = j;
				} else {
					break;
				}
			}
			if (last >= 0 && currentMs < lineTimings[last].endMs + lingerMs) {
				result.push(last);
			}
		}

		return result;
	});

	// Lingering lines (completed within lingerMs)
	const lingeredIndices = $derived.by(() => {
		if (!lyrics?.synced || lingerMs <= 0 || !lineTimings.length) return [];
		const currentMs = posMs;
		const result: number[] = [];
		for (let j = 0; j < lineTimings.length; j++) {
			const { endMs } = lineTimings[j];
			if (currentMs >= endMs && currentMs < endMs + lingerMs) {
				result.push(j);
			}
		}
		return result;
	});

	// Auto-scroll target: Only scroll to next lyric when the previous line is actually done!
	const scrollTargetIndex = $derived.by(() => {
		if (!lyrics?.synced || !lineTimings.length) return -1;
		const currentMs = posMs;

		if (activeIndices.length > 0) {
			// If active line(s) exist, find the first active line that is NOT yet done.
			// As long as the line is singing, keep focus on it!
			const firstNotDone = activeIndices.find((idx) => currentMs < lineTimings[idx].endMs);
			if (firstNotDone !== undefined) {
				return firstNotDone;
			}
			return activeIndices[activeIndices.length - 1];
		}

		// Gap between cues: stay on last finished line until next line is starting
		let lastDone = -1;
		for (let j = 0; j < lineTimings.length; j++) {
			if (currentMs >= lineTimings[j].endMs) {
				lastDone = j;
			} else {
				break;
			}
		}
		if (lastDone + 1 < lineTimings.length) {
			if (currentMs >= lineTimings[lastDone + 1].startMs - 350) {
				return lastDone + 1;
			}
		}
		return lastDone;
	});

	// Auto-scroll pauses while the user is scrolling (wheel/touch/scrollbar), resumes after 3s.
	let userScrollUntil = 0;
	let hasScrolled = false;
	let springRaf = 0;
	let springPos = 0;
	let springTarget = 0;
	let springVelocity = 0;

	// Limusic / Better Lyrics staggered line-to-line glide animation.
	const SCROLL_EASE = 'cubic-bezier(0.86, 0, 0.2, 1)';
	let gliding: Animation[] = [];

	function scrollMs(rel: number, ahead: boolean): number {
		const n = Math.abs(rel);
		if (ahead && n > 0) return 750 + Math.min(n, 6) * 20;
		return 750 + Math.log(n + 2) * 80 + (n + 1) * 20;
	}

	function stopGlide() {
		for (const a of gliding) a.cancel();
		gliding = [];
		if (springRaf) {
			cancelAnimationFrame(springRaf);
			springRaf = 0;
		}
		springVelocity = 0;
	}

	function glideTo(box: HTMLElement, i: number, smooth: boolean) {
		const rows = box.querySelectorAll<HTMLElement>('[data-line]');
		const line = rows[i];
		if (!line) return;
		const h = box.clientHeight;
		const from = box.scrollTop;
		const to = Math.max(
			0,
			Math.min(box.scrollHeight - h, line.offsetTop + line.offsetHeight / 2 - h * 0.42)
		);
		const delta = to - from;
		if (Math.abs(delta) < 1) return;
		box.scrollTo({ top: to, behavior: 'instant' });
		gliding = gliding.filter((a) => a.playState === 'running');
		if (!smooth) {
			for (const a of gliding) a.cancel();
			gliding = [];
			return;
		}
		const shift = Math.max(-h, Math.min(h, delta));
		const near = [rows[i - 1], rows[i + 1]]
			.filter(Boolean)
			.map((r) => Math.abs(r.offsetTop - line.offsetTop));
		const step = near.length ? Math.min(...near) : line.offsetHeight;
		const reduced =
			typeof window !== 'undefined' &&
			window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
		const stagger = reduced ? 0 : Math.min(1, step / Math.abs(delta));
		const base = scrollMs(0, false);
		const moving = new Set(gliding.map((a) => (a.effect as KeyframeEffect | null)?.target));
		rows.forEach((row, j) => {
			const top = row.offsetTop - to;
			const off =
				Math.max(top, top + shift) + row.offsetHeight < 0 || Math.min(top, top + shift) > h;
			if (off && !moving.has(row)) return;
			const rel = j - i;
			const ahead = delta > 0 ? rel < 0 : rel > 0;
			gliding.push(
				row.animate([{ translate: `0 ${shift}px` }, { translate: '0 0' }], {
					duration: base + (scrollMs(rel, ahead) - base) * stagger,
					easing: SCROLL_EASE,
					composite: 'add'
				})
			);
		});
	}

	function onUserScroll() {
		stopGlide();
		userScrollUntil = Date.now() + 3000;
	}

	$effect(() => () => stopGlide());

	let containerHeight = $state(0);
	const lyricPadPx = $derived(Math.max(20, Math.round(containerHeight * 0.38)));

	$effect(() => {
		const el = scroller;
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

	let wasExpanded: boolean | undefined;

	$effect(() => {
		const i = scrollTargetIndex;
		void containerHeight;
		if (expanded !== wasExpanded) {
			wasExpanded = expanded;
			hasScrolled = false;
			userScrollUntil = 0;
		}
		if (!scroller) return;
		if (i < 0) {
			if (!hasScrolled) {
				// Lyrics loaded but no active cue yet (lead-in silence) — scroll to first line
				// so the user can read ahead rather than staring at a blank top.
				const firstLine = lyrics?.lines?.length ? scroller.querySelector('[data-line="0"]') : null;
				if (firstLine) {
					const lineRect = firstLine.getBoundingClientRect();
					const boxRect = scroller.getBoundingClientRect();
					scroller.scrollTo({
						top: scroller.scrollTop + (lineRect.top - boxRect.top) - (boxRect.height - lineRect.height) / 2,
						behavior: 'instant'
					});
				} else {
					scroller.scrollTo({ top: 0, behavior: 'instant' });
				}
			}
			return;
		}
		if (Date.now() < userScrollUntil) return;
		glideTo(scroller, i, hasScrolled);
		hasScrolled = true;
	});

	// Autoscroll for unsynced (plain) lyrics based on playback progress
	const durationNum = $derived(playback.duration || durationSecs(playback.now?.duration) || 0);
	const unsyncedProgress = $derived(
		durationNum > 6 ? Math.min(Math.max((playback.position - 2) / (durationNum - 4), 0), 1) : 0
	);

	$effect(() => {
		if (lyrics?.synced || !lyrics || !scroller || loading || Date.now() < userScrollUntil) return;
		const progress = unsyncedProgress;
		const maxScroll = scroller.scrollHeight - scroller.clientHeight;
		if (maxScroll > 0) {
			scroller.scrollTo({
				top: progress * maxScroll,
				behavior: 'smooth'
			});
		}
	});

	function seekTo(line: api.LyricLine) {
		if (line.time_ms === undefined) return;
		const secs = line.time_ms / 1000;
		playback.position = secs;
		userScrollUntil = 0;
		api.seek(secs);
	}

	function getWordProgress(word: api.LyricWord, currentMs: number): number {
		if (currentMs <= word.start_ms) return 0;
		if (currentMs >= word.end_ms) return 1;
		const dur = word.end_ms - word.start_ms;
		if (dur <= 0) return 1;
		return (currentMs - word.start_ms) / dur;
	}

	// 5th-order smootherstep for buttery smooth interpolation without abrupt starts or stops
	function easeSwipe(t: number): number {
		const c = Math.max(0, Math.min(1, t));
		return c * c * c * (c * (c * 6 - 15) + 10);
	}

	function formatGlowFilter(baseRadius: number, baseAlpha: number, glow: number): string {
		if (glow <= 0) return '';
		const r1 = (baseRadius * glow).toFixed(1);
		const a1 = Math.min(1, baseAlpha * glow).toFixed(2);
		if (glow > 1.0) {
			const extra = glow - 1.0;
			const r2 = (baseRadius * (1.2 + extra * 1.4)).toFixed(1);
			const a2 = Math.min(0.85, baseAlpha * extra * 0.75).toFixed(2);
			return ` filter: drop-shadow(0 0 ${r1}px rgba(255,255,255,${a1})) drop-shadow(0 0 ${r2}px rgba(255,255,255,${a2}));`;
		}
		return ` filter: drop-shadow(0 0 ${r1}px rgba(255,255,255,${a1}));`;
	}

	function wordMotionCss(
		rawProgress: number,
		progress: number,
		currentMs: number,
		endMs: number,
		bounce: number,
		glow: number,
		activeBaseGlow: number,
		activePulseGlow: number
	): string {
		const speed = Math.max(0.25, appearance.lyricsBounceSpeed);
		if (rawProgress <= 0) {
			return 'transform: translate3d(0, 0px, 0) scale(1); will-change: transform;';
		}
		if (rawProgress >= 1) {
			// Match the exact lift and scale reached at progress = 1 so settle starts with zero snap.
			const endMotionT = Math.min(1, speed);
			const endRise = 1 - Math.pow(1 - endMotionT, 3);
			const endPulse = Math.sin(endMotionT * Math.PI);
			const startDropPx = -(endRise * 3.2 + endPulse * 2.0) * bounce;
			const startScale = 1 + endPulse * 0.03 * bounce;
			const afterMs = Math.max(0, currentMs - endMs);
			const settleMs = Math.round(300 / speed);
			const settleT = Math.min(1, afterMs / settleMs);
			const easeOut = 1 - Math.pow(1 - settleT, 3);
			const dropPx = startDropPx * (1 - easeOut);
			const scale = 1 + (startScale - 1) * (1 - easeOut);
			const glowCss = formatGlowFilter(4.0, 0.18 * (1 - easeOut), glow);
			return settleT >= 1
				? 'transform: translate3d(0, 0px, 0) scale(1);'
				: `transform: translate3d(0, ${dropPx.toFixed(2)}px, 0) scale(${scale.toFixed(4)});${glowCss} will-change: transform;`;
		}
		// Scale motion phase independently so text sweep stays synced to audio timestamps.
		const motionT = Math.min(1, progress * speed);
		const rise = 1 - Math.pow(1 - motionT, 3);
		const pulse = Math.sin(motionT * Math.PI);
		const liftPx = -(rise * 3.2 + pulse * 2.0) * bounce;
		const scale = 1 + pulse * 0.03 * bounce;
		const glowCss = formatGlowFilter(4 + pulse * 10, activeBaseGlow + pulse * activePulseGlow, glow);
		return `transform: translate3d(0, ${liftPx.toFixed(2)}px, 0) scale(${scale.toFixed(4)});${glowCss} will-change: transform;`;
	}

	function getWordRenderInfo(word: api.LyricWord, currentMs: number, style: LyricsAnimationStyle) {
		const rawProgress = getWordProgress(word, currentMs);
		const isCurrent = rawProgress > 0 && rawProgress < 1;
		const isFinished = rawProgress >= 1;
		const progress = easeSwipe(rawProgress);
		const pct = Math.min(100, Math.max(0, Math.round(progress * 100)));
		const bounce = Math.max(0, appearance.lyricsBounce);
		const glow = Math.max(0, appearance.lyricsGlow);

		if (style === 'spicy') {
			const dim = 'color-mix(in srgb, var(--foreground) 34%, transparent)';
			if (rawProgress <= 0) {
				return {
					bg: `linear-gradient(90deg, ${dim} 0%, ${dim} 100%)`,
					cls: '',
					style: 'transform: translate3d(0, 0px, 0) scale(1); will-change: transform;'
				};
			}
			const lead = Math.max(0, pct - 2);
			const feather = Math.min(100, pct + 4);
			return {
				bg: isFinished
					? 'linear-gradient(90deg, var(--foreground) 0%, var(--foreground) 100%)'
					: `linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${lead}%, ${dim} ${feather}%, ${dim} 100%)`,
				cls: '',
				style: wordMotionCss(rawProgress, progress, currentMs, word.end_ms, bounce, glow, 0.18, 0.48)
			};
		}
		if (style === 'og') {
			return {
				bg: `linear-gradient(90deg, var(--primary) 0%, var(--primary) ${pct}%, var(--muted-foreground) ${Math.min(100, pct + 1)}%, var(--muted-foreground) 100%)`,
				cls: '',
				style: wordMotionCss(rawProgress, progress, currentMs, word.end_ms, bounce, glow, 0.14, 0.36)
			};
		}
		// 'none' / static
		const solid = isFinished || isCurrent ? 100 : 0;
		return {
			bg: `linear-gradient(90deg, var(--foreground) ${solid}%, var(--muted-foreground) ${solid}%)`,
			cls: '',
			style: ''
		};
	}

	function getSpicyLineSweepBg(index: number, currentMs: number): string {
		const timing = lineTimings[index];
		const dim = 'color-mix(in srgb, var(--foreground) 38%, transparent)';
		if (!timing || timing.endMs <= timing.startMs) return '';
		const raw = (currentMs - timing.startMs) / (timing.endMs - timing.startMs);
		const glow = Math.max(0, appearance.lyricsGlow);
		const glowCss = formatGlowFilter(14, 0.45, glow);
		if (raw <= 0) {
			return `background-image: linear-gradient(90deg, ${dim} 0%, ${dim} 100%);`;
		}
		if (raw >= 1) {
			return `background-image: linear-gradient(90deg, var(--foreground) 0%, var(--foreground) 100%);${glowCss}`;
		}
		const pct = Math.round(easeSwipe(raw) * 100);
		const lead = Math.max(0, pct - 2);
		const feather = Math.min(100, pct + 4);
		return `background-image: linear-gradient(90deg, var(--foreground) 0%, var(--foreground) ${lead}%, ${dim} ${feather}%, ${dim} 100%);${glowCss}`;
	}

	function getLineFallbackClass(isHighlight: boolean, style: LyricsAnimationStyle): string {
		if (!isHighlight) return '';
		if (style === 'spicy') return 'bg-clip-text text-transparent [-webkit-text-fill-color:transparent] font-bold';
		if (style === 'og') return 'text-foreground font-bold';
		return 'text-foreground font-bold';
	}

	function getLineClasses(isHighlight: boolean, isPast: boolean, dist: number, style: LyricsAnimationStyle): string {
		if (isHighlight) {
			if (style === 'spicy') return 'scale-[1.03] -translate-y-0.5 text-foreground font-bold opacity-100 blur-0';
			if (style === 'og') return 'scale-[1.03] translate-y-0 text-foreground font-bold opacity-100 blur-0';
			return 'scale-100 translate-y-0 text-foreground font-bold opacity-100 blur-0';
		}

		if (isPast) {
			if (style === 'spicy') {
				if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/75 opacity-65 blur-[0.35px] hover:blur-none hover:opacity-95';
				if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/55 opacity-45 blur-[0.9px] hover:blur-none hover:opacity-90';
				return 'scale-100 translate-y-0 font-medium text-muted-foreground/45 opacity-30 blur-[1.6px] hover:blur-none hover:opacity-85';
			}
			if (style === 'og') {
				return 'scale-100 translate-y-0 font-semibold text-muted-foreground/60 opacity-60 blur-0 hover:opacity-90';
			}
			return 'scale-100 translate-y-0 font-normal text-muted-foreground/40 opacity-40 blur-0 hover:opacity-80';
		}

		if (style === 'spicy') {
			if (dist === 1) return 'scale-100 translate-y-0 font-semibold text-muted-foreground/80 opacity-65 blur-[0.35px] hover:blur-none hover:opacity-95';
			if (dist === 2) return 'scale-100 translate-y-0 font-medium text-muted-foreground/60 opacity-45 blur-[0.9px] hover:blur-none hover:opacity-90';
			return 'scale-100 translate-y-0 font-medium text-muted-foreground/50 opacity-30 blur-[1.6px] hover:blur-none hover:opacity-85';
		}
		if (style === 'og') {
			return 'scale-100 translate-y-0 font-semibold text-muted-foreground/75 opacity-75 blur-0 hover:opacity-100';
		}
		return 'scale-100 translate-y-0 font-normal text-muted-foreground/55 opacity-55 blur-0 hover:opacity-85';
	}
	function shouldShowTranslation(mainText: string, translationText?: string | null): boolean {
		if (!translationText || !translationText.trim()) return false;
		if (!prefs.hideChineseTranslationsForEnglish) return true;

		// Check if translation contains Chinese characters
		const hasChineseChars = /[\u4e00-\u9fff\u3400-\u4dbf]/.test(translationText);
		if (!hasChineseChars) return true;

		// Check if main line contains Chinese characters
		const mainHasChinese = /[\u4e00-\u9fff\u3400-\u4dbf]/.test(mainText);
		// Check if main line contains English/Latin characters
		const mainHasLatin = /[a-zA-Z]/.test(mainText);

		// Hide only if the main line is in English/Latin and has no Chinese characters
		if (mainHasLatin && !mainHasChinese) {
			return false;
		}

		return true;
	}
</script>

<div class="relative flex min-h-0 flex-1 flex-col overflow-hidden">
	{#if !loading && amLyricsTtml}
		<AmLyricsView ttml={amLyricsTtml} {expanded} {compact} showRomanized={prefs.showRomanizedLyrics} />
	{:else}
	<!-- svelte-ignore a11y_no_static_element_interactions -- handlers only detect scroll intent -->
	<div
		bind:this={scroller}
		onwheel={onUserScroll}
		ontouchmove={onUserScroll}
		onpointerdown={onUserScroll}
		class="lyrics-scroller relative min-h-0 flex-1 overflow-y-auto {compact
			? 'px-3 py-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden'
			: expanded
				? 'px-10 py-6'
				: 'px-5 py-4'}"
		style="mask-image: linear-gradient(to bottom, transparent 0%, black 6%, black 94%, transparent 100%); -webkit-mask-image: linear-gradient(to bottom, transparent 0%, black 6%, black 94%, transparent 100%);"
	>
		{#if loading}
			<div class="space-y-3">
				{#each { length: 8 } as _, i (i)}
					<div class="h-5 animate-pulse rounded bg-muted" style="width:{55 + ((i * 17) % 40)}%"></div>
				{/each}
			</div>
		{:else if lyrics && lyrics.synced}
			<!-- Proportional container-height padding so first, active, and last lyrics center at any container size -->
			<div
				class="{expanded ? 'mx-auto max-w-3xl' : ''}"
				style="padding-top: {lyricPadPx}px; padding-bottom: {lyricPadPx}px;"
			>
				{#each lyrics.lines as line, i (i)}
					{@const timing = lineTimings[i]}
					{@const isActive = activeIndices.includes(i)}
					{@const isLingered = lingeredIndices.includes(i)}
					{@const isHighlight = isActive || isLingered}
					{@const isPast = timing ? posMs >= timing.endMs + lingerMs : false}
					{@const dist = isHighlight
						? 0
						: activeIndices.length > 0
							? Math.min(...activeIndices.map((a) => Math.abs(i - a)))
							: scrollTargetIndex >= 0
								? Math.abs(i - scrollTargetIndex)
								: 99}
					{@const align = lineAligns[i] ?? 'left'}
					{@const alignCls =
						align === 'right'
							? 'origin-right text-right'
							: align === 'center'
								? 'origin-center text-center'
								: 'origin-left text-left'}
					{@const flexAlignCls =
						align === 'right'
							? 'justify-end'
							: align === 'center'
								? 'justify-center'
								: 'justify-start'}
					<button
						data-line={i}
						onclick={() => seekTo(line)}
						style="font-family: var(--font-lyrics, var(--font-heading, inherit));"
						class="group/lyric-line block w-full cursor-pointer leading-snug transition-[transform,opacity,filter] duration-300 ease-out hover:text-foreground {alignCls}
							{expanded ? 'py-3.5 text-3xl sm:text-4xl' : compact ? 'py-1 text-sm' : 'py-2.5 text-xl'}
							{getLineClasses(isHighlight, isPast, dist, currentAnimStyle)}"
					>
						{#if line.words && line.words.length > 0}
							<!-- Word-by-Word Animation Sweep with selectable styles -->
							<span class="inline-flex flex-wrap items-baseline {flexAlignCls}">
								{#each line.words as word, wIdx (wIdx)}
									{@const isWordEnd = word.text.endsWith(' ')}
									{@const cleanText = word.text.trimEnd()}
									{#if isHighlight}
										{@const renderInfo = getWordRenderInfo(word, posMs, currentAnimStyle)}
										<span
											class="inline-block bg-clip-text text-transparent [-webkit-text-fill-color:transparent] {currentAnimStyle === 'spicy' ? '' : 'transition-transform duration-100 ease-out'} {isWordEnd
												? 'mr-[0.26em]'
												: ''} {renderInfo.cls}"
											style="background-image: {renderInfo.bg}; {renderInfo.style}"
										>
											{cleanText}
										</span>
									{:else}
										<span
											class="inline-block {isWordEnd ? 'mr-[0.26em]' : ''} {isPast
												? 'text-muted-foreground/40'
												: 'text-muted-foreground/70'}"
										>
											{cleanText}
										</span>
									{/if}
								{/each}
							</span>
						{:else}
							<span
								class="{getLineFallbackClass(isHighlight, currentAnimStyle)}"
								style={isHighlight
									? currentAnimStyle === 'spicy'
										? getSpicyLineSweepBg(i, posMs)
										: currentAnimStyle === 'og'
											? formatGlowFilter(10, 0.25, Math.max(0, appearance.lyricsGlow)).trim() || undefined
											: undefined
									: undefined}
							>
								{line.text || '♪'}
							</span>
						{/if}

						<!-- Romanized reading sub-line (smaller, sweeps word-by-word with the lyric) -->
						{#if prefs.showRomanizedLyrics && line.romanized}
							<span
								class="mt-0.5 block text-[length:max(0.54em,11px)] font-medium tracking-wide leading-snug"
							>
								{#if line.romanized_words && line.romanized_words.length > 0}
									<span class="inline-flex flex-wrap items-baseline {flexAlignCls}">
										{#each line.romanized_words as rWord, rwIdx (rwIdx)}
											{@const rEnd = rWord.text.endsWith(' ')}
											{@const rClean = rWord.text.trimEnd()}
											{#if isHighlight}
												{@const rInfo = getWordRenderInfo(rWord, posMs, currentAnimStyle)}
												<span
													class="inline-block bg-clip-text text-transparent [-webkit-text-fill-color:transparent] {rEnd ? 'mr-[0.26em]' : ''} {rInfo.cls}"
													style="background-image: {rInfo.bg}; {rInfo.style}"
												>
													{rClean}
												</span>
											{:else}
												<span
													class="inline-block {rEnd ? 'mr-[0.26em]' : ''} {isPast
														? 'text-muted-foreground/35'
														: 'text-muted-foreground/55'}"
												>
													{rClean}
												</span>
											{/if}
										{/each}
									</span>
								{:else}
									<span
										class={isHighlight
											? currentAnimStyle === 'spicy'
												? 'bg-clip-text text-transparent [-webkit-text-fill-color:transparent]'
												: 'text-foreground/80'
											: 'text-muted-foreground/55'}
										style={isHighlight && currentAnimStyle === 'spicy' ? getSpicyLineSweepBg(i, posMs) : undefined}
									>
										{line.romanized}
									</span>
								{/if}
							</span>
						{/if}

						<!-- Translation line rendering -->
						{#if line.translation && shouldShowTranslation(line.text, line.translation)}
							<p
								class="mt-1 text-sm font-normal italic tracking-wide transition-opacity {isHighlight
									? 'text-foreground/80 opacity-90'
									: 'text-muted-foreground/50 opacity-60'}"
							>
								{line.translation}
							</p>
						{/if}
					</button>
				{/each}
			</div>
		{:else if lyrics}
			<div
				style="font-family: var(--font-lyrics, var(--font-heading, inherit));"
				class="space-y-3 leading-relaxed text-foreground/90 {expanded
					? 'mx-auto max-w-3xl text-2xl py-12 space-y-5 font-bold'
					: compact
						? 'text-xs py-2'
						: 'text-[16px] py-4 font-semibold'}"
			>
				{#each lyrics.lines as line, i (i)}
					{#if line.text}
						<div class="transition-opacity hover:opacity-100 opacity-80">
							<p>{line.text}</p>
							{#if prefs.showRomanizedLyrics && line.romanized}
								<p class="text-xs text-muted-foreground/80 mt-0.5">{line.romanized}</p>
							{/if}
							{#if line.translation && shouldShowTranslation(line.text, line.translation)}
								<p class="text-xs italic text-muted-foreground mt-1">{line.translation}</p>
							{/if}
						</div>
					{:else}
						<div class="h-4"></div>
					{/if}
				{/each}
			</div>
		{:else}
			<div class="py-8 text-center flex flex-col items-center gap-2">
				<p class="text-sm text-muted-foreground">No lyrics found for this track.</p>
				{#if !loading && playback.now && !compact}
					<button
						onclick={() => (pickerOpen = true)}
						class="px-3 py-1.5 rounded-lg bg-muted/60 hover:bg-muted text-xs font-medium text-foreground transition-colors inline-flex items-center gap-1.5 cursor-pointer"
					>
						<svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
							<path
								stroke-linecap="round"
								stroke-linejoin="round"
								stroke-width="2"
								d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"
							/>
						</svg>
						Search other lyric sources
					</button>
				{/if}
			</div>
		{/if}
	</div>
	{/if}

	<!-- Bottom Dock / Toolbar -->
	{#if !loading && playback.now && (!compact || (lyrics && (lyrics.source === 'Unison' || lyrics.source === 'Karaoke Mugen / kara.moe')))}
		<div class="flex items-center justify-between gap-2 border-t border-border/40 px-4 py-2 text-xs text-muted-foreground">
			<div class="flex items-center gap-1.5 min-w-0 flex-1">
				{#if compact && lyrics}
					{#if lyrics.source === 'Unison'}
						<a
							href="https://unison.boidu.dev"
							target="_blank"
							rel="external noreferrer"
							class="hover:text-foreground underline underline-offset-2"
						>Lyrics from Unison</a>
					{:else}
						<span>{lyrics.source.startsWith('Source:') ? lyrics.source : `Lyrics from ${lyrics.source}`}</span>
					{/if}
				{:else if !compact}
					<LyricsSourcePopover
						{lyrics}
						videoId={playback.now.videoId}
						title={playback.now.title}
						artists={playback.now.artists}
						album={currentAlbum}
						duration={durationSecs(playback.now.duration)}
						bind:open={pickerOpen}
					/>
				{/if}
			</div>
			{#if !compact}
				<div class="flex items-center gap-1.5 shrink-0">
					{#if hasRomanized}
						<button
							onclick={toggleRomanized}
							class="inline-flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-full text-xs font-semibold leading-none transition-colors {prefs.showRomanizedLyrics
								? 'bg-primary/15 text-primary'
								: 'hover:bg-foreground/10 hover:text-foreground'}"
							title="Toggle romanized lyrics"
							aria-label="Toggle romanized lyrics"
							aria-pressed={prefs.showRomanizedLyrics}
						>
							漢
						</button>
					{/if}
					{#if !link.remote}<KaraokeButton />{/if}
				</div>
			{/if}
		</div>
	{/if}
</div>

